//! Keeps sketch constraints true after every command: renumbers them when elements come and go, and re-solves
//! the sketch when an element was changed (the changed elements hold still; the others follow).

use std::collections::BTreeSet;

use shapecraft_doc::constraints::{self, Constraint, Element};
use shapecraft_doc::{Document, SketchEntity};

use crate::{EngineError, Result, Session};

/// For each old element, where it went in the new list (matching unchanged elements in order).
fn match_elements(old: &[SketchEntity], new: &[SketchEntity]) -> Vec<Option<u32>> {
    let mut used = vec![false; new.len()];
    old.iter()
        .map(|e| {
            let j = new.iter().enumerate().position(|(j, n)| !used.get(j).copied().unwrap_or(true) && n == e)?;
            if let Some(u) = used.get_mut(j) {
                *u = true;
            }
            Some(j as u32)
        })
        .collect()
}

/// The curves `new`, edited from `old`, moved to where the constraints hold: the edited ones stay as they are for as
/// long as there's a solution that way, and the rest follow. `None` when the constraints can't all hold.
pub(crate) fn follow(old: &[SketchEntity], new: &[SketchEntity], cs: &[Constraint]) -> Option<Vec<SketchEntity>> {
    let pinned: BTreeSet<u32> = old.iter().zip(new).enumerate().filter(|(_, (a, b))| a != b).map(|(i, _)| i as u32).collect();
    let solve = |cs: &[Constraint], pinned: &BTreeSet<u32>| constraints::solve(new, cs, pinned);
    let hosts = &constraints::hosts(cs) - &pinned;
    // A changed line that ends on a circle slides along it: its other points stay where they were put.
    let sliding = || {
        let mut held = cs.to_vec();
        for (&entity, e) in pinned.iter().filter_map(|i| Some((i, new.get(*i as usize)?))) {
            for (index, p) in (0..).zip(constraints::points(e)) {
                let a = Element::Point { entity, index };
                let on_host = |c: &Constraint| matches!(c, Constraint::Coincident { a: x, b: Element::Curve { .. } } if *x == a);
                if !cs.iter().any(on_host) {
                    held.push(Constraint::Coincident { a, b: Element::origin_at(p)? });
                }
            }
        }
        solve(&held, &hosts)
    };
    let around_hosts = || if hosts.is_empty() { None } else { solve(cs, &(&pinned | &hosts)).or_else(sliding) };
    // If the changed elements can't hold still (they're constrained themselves), let everything move a little.
    around_hosts().or_else(|| solve(cs, &pinned)).or_else(|| solve(cs, &BTreeSet::new()))
}

impl Session {
    /// Marks what a drawing command added to a sketch as construction geometry ("construction": true).
    pub(crate) fn mark_construction(&mut self, before: &Document) {
        for sk in &mut self.doc.sketches {
            let old = before.sketches.iter().find(|o| o.id == sk.id).map_or(0, |o| o.entities.len());
            for i in old..sk.entities.len() {
                sk.construction.insert(i as u32);
            }
        }
    }

    pub(crate) fn keep_constraints(&mut self, before: &Document) -> Result<()> {
        self.keep_constraints_only(before)?;
        self.keep_patterns(before);
        Ok(())
    }

    /// Linked sketch patterns: renumbered when curves come and go (dropped when one of theirs is gone), and their
    /// copies remade from the source curves after every change.
    fn keep_patterns(&mut self, before: &Document) {
        for sk in &mut self.doc.sketches {
            if sk.patterns.is_empty() {
                continue;
            }
            let old = before.sketches.iter().find(|o| o.id == sk.id);
            if let Some(old) = old.filter(|o| o.entities.len() != sk.entities.len() && o.patterns == sk.patterns) {
                let map = match_elements(&old.entities, &sk.entities);
                let f = |e: &u32| map.get(*e as usize).copied().flatten();
                sk.patterns = std::mem::take(&mut sk.patterns)
                    .into_iter()
                    .filter_map(|mut pt| {
                        pt.source = pt.source.iter().map(f).collect::<Option<_>>()?;
                        pt.copies = pt.copies.iter().map(|c| c.iter().map(f).collect::<Option<_>>()).collect::<Option<_>>()?;
                        Some(pt)
                    })
                    .collect();
            }
            if old.is_some_and(|o| o.entities == sk.entities) {
                continue;
            }
            let mut patterns = std::mem::take(&mut sk.patterns);
            patterns.retain(|pt| {
                let mut k = 0;
                for m in &pt.maps {
                    let m = glam::DAffine2::from_cols_array(m);
                    for &src in &pt.source {
                        let (Some(e), Some(slots)) = (sk.entities.get(src as usize), pt.copies.get(k)) else { return false };
                        let made = shapecraft_doc::sketch_ops::transform(e, m);
                        // A source curve that now makes a different number of pieces unlinks the pattern.
                        if made.len() != slots.len() || slots.iter().any(|&i| i as usize >= sk.entities.len()) {
                            return false;
                        }
                        for (&i, piece) in slots.iter().zip(made) {
                            sk.entities[i as usize] = piece;
                        }
                        k += 1;
                    }
                }
                true
            });
            sk.patterns = patterns;
        }
    }

    fn keep_constraints_only(&mut self, before: &Document) -> Result<()> {
        let renumbered = self.renumbered.take();
        for sk in &mut self.doc.sketches {
            if sk.constraints.is_empty() && sk.construction.is_empty() && sk.starts.is_empty() {
                continue;
            }
            let Some(old) = before.sketches.iter().find(|o| o.id == sk.id) else { continue };
            if old.entities == sk.entities {
                continue;
            }
            if old.entities.len() != sk.entities.len() {
                // Elements were added, removed or split: follow the unchanged ones, drop what depended on the rest.
                // (Constraints added by this command already use the new numbering.)
                // Rectangles' start marks follow too, unless this command set them itself (Trim renumbers its own
                // constraints but not these).
                if old.starts == sk.starts {
                    let map = match_elements(&old.entities, &sk.entities);
                    let f = |e: u32| map.get(e as usize).copied().flatten();
                    sk.starts = old.starts.iter().filter_map(|e| e.remapped(&f)).collect();
                }
                if old.constraints == sk.constraints && renumbered != Some(sk.id) {
                    let map = match_elements(&old.entities, &sk.entities);
                    let f = |e: u32| map.get(e as usize).copied().flatten();
                    sk.constraints = old.constraints.iter().filter_map(|c| c.remapped(&f)).collect();
                    // Keep what this command itself marked: new elements nothing old maps onto.
                    let images: BTreeSet<u32> = map.iter().flatten().copied().collect();
                    let added: Vec<u32> =
                        sk.construction.iter().copied().filter(|&i| i as usize >= old.entities.len() && !images.contains(&i)).collect();
                    sk.construction = old.construction.iter().filter_map(|&e| f(e)).chain(added).collect();
                }
                // A rectangle that lost a side has no middle any more.
                sk.drop_broken();
                continue;
            }
            // Same elements, some reshaped: those stay as the user made them and the rest follow.
            constraints::reread_offsets(&old.entities, &sk.entities, &mut sk.constraints);
            match follow(&old.entities, &sk.entities, &sk.constraints) {
                Some(solved) => {
                    constraints::reread_offsets(&old.entities, &solved, &mut sk.constraints);
                    sk.entities = solved;
                }
                None => return Err(EngineError::NotAvailable("that change breaks the sketch's constraints".into())),
            }
        }
        Ok(())
    }
}
