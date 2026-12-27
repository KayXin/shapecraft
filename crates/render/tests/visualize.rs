//! Visualization's light, floor shadows, picture materials and depth of field, checked in rendered pixels. Every test
//! returns early where there's no graphics adapter. SHAPECRAFT_TEST_DEVICE picks another than the usual one: `dx12`,
//! `vulkan`, `metal` or `gl`, with `:soft` after it for the software one.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use glam::{DVec2, DVec3};
use shapecraft_doc::{Appearance, Body, DecalImage, Document, Ground, HdrPixels, ItemId, Panorama};
use shapecraft_kernel::Mesh;
use shapecraft_render::{Camera, Renderer, Rgba, SceneColors, SceneInput, StandardView};

const SIZE: (u32, u32) = (400, 300);
const BACKDROP: u32 = 0xdcdcdc;

fn device() -> Option<Renderer> {
    let Ok(wanted) = std::env::var("SHAPECRAFT_TEST_DEVICE") else { return Renderer::headless().ok() };
    let (name, force_fallback_adapter) = wanted.strip_suffix(":soft").map_or((wanted.as_str(), false), |n| (n, true));
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = match name {
        "dx12" => wgpu::Backends::DX12,
        "vulkan" => wgpu::Backends::VULKAN,
        "metal" => wgpu::Backends::METAL,
        "gl" => wgpu::Backends::GL,
        other => panic!("no such device: {other}"),
    };
    let options = wgpu::RequestAdapterOptions { force_fallback_adapter, ..Default::default() };
    let adapter = pollster::block_on(wgpu::Instance::new(descriptor).request_adapter(&options)).expect("the device asked for");
    eprintln!("on {:?}", adapter.get_info());
    let wants = wgpu::DeviceDescriptor { required_limits: adapter.limits(), ..Default::default() };
    let (device, queue) = pollster::block_on(adapter.request_device(&wants)).expect("a device");
    Some(Renderer::new(device, queue, &adapter))
}

struct NoShape;
impl shapecraft_kernel::ShapeData for NoShape {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// A closed box, faces 0–5, its corners not shared.
fn block(lo: [f32; 3], hi: [f32; 3]) -> Mesh {
    let mut m = Mesh::default();
    for axis in 0..3usize {
        for up in [false, true] {
            let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
            let base = m.positions.len() as u32;
            for (a, b) in [(false, false), (true, false), (true, true), (false, true)] {
                let mut p = lo;
                p[axis] = if up { hi[axis] } else { lo[axis] };
                p[u] = if a { hi[u] } else { lo[u] };
                p[v] = if b { hi[v] } else { lo[v] };
                m.positions.push(p);
                let mut n = [0.0; 3];
                n[axis] = if up { 1.0 } else { -1.0 };
                m.normals.push(n);
            }
            m.indices.extend(if up { [0, 1, 2, 0, 2, 3] } else { [0, 2, 1, 0, 3, 2] }.map(|i| base + i));
            m.triangle_faces.extend([axis as u32 * 2 + u32::from(up); 2]);
        }
    }
    m
}

fn look(color: [f32; 3], metal: f32, gloss: f32) -> Appearance {
    Appearance { color, metal, gloss, ..Default::default() }
}

fn doc_of(bodies: Vec<(Mesh, Appearance)>) -> Document {
    let mut doc = Document::new("t");
    for (i, (mesh, look)) in bodies.into_iter().enumerate() {
        doc.bodies.push(Body {
            id: ItemId(i as u64 + 1),
            name: "Body".into(),
            shape: shapecraft_kernel::Shape::new(NoShape),
            mesh: Arc::new(mesh),
            visible: true,
            appearance: Some(look),
            face_colors: Vec::new(),
            facets: None,
        });
    }
    doc
}

struct Shot {
    px: Vec<u8>,
    camera: Camera,
}

impl Shot {
    fn at(&self, x: u32, y: u32) -> [u8; 3] {
        let i = ((y * SIZE.0 + x) * 4) as usize;
        [self.px[i], self.px[i + 1], self.px[i + 2]]
    }

    /// The pixel a point of the model lands on.
    fn seen(&self, p: DVec3) -> (u32, u32) {
        let (s, _) = self.camera.project(p, DVec2::new(SIZE.0.into(), SIZE.1.into())).unwrap();
        (s.x as u32, s.y as u32)
    }

    fn of(&self, p: DVec3) -> [u8; 3] {
        let (x, y) = self.seen(p);
        self.at(x, y)
    }
}

fn shoot(r: &mut Renderer, doc: &Document, camera: Camera, presentation: bool) -> Shot {
    let scene = SceneInput {
        doc,
        selection: &[],
        hover: None,
        active_sketch: None,
        plane_tiles: &[],
        overlays: &[],
        colors: SceneColors::default(),
        show_axes: false,
        show_edges: false,
        show_hidden_edges: false,
        show_decals: true,
        grid: None,
        grid_step: None,
        display: Default::default(),
        section: None,
        presentation,
        backdrop: Rgba::hex(BACKDROP),
        shadow: 0.4,
        ghosts: &[],
        tints: &[],
        drawn: &[],
        defined: &[],
        boxing: false,
        bare: false,
    };
    r.render(&scene, &camera, SIZE).expect("rendered");
    let (_, _, px) = r.read_pixels().expect("pixels");
    Shot { px, camera }
}

fn above(distance: f64) -> Camera {
    Camera { pitch: 0.7, ..Camera::standard(StandardView::Default, DVec3::ZERO, distance) }
}

fn far_off(a: [u8; 3], b: [u8; 3]) -> u8 {
    (0..3).map(|i| a[i].abs_diff(b[i])).max().unwrap()
}

/// How much redder than blue.
fn warmth(c: [u8; 3]) -> i32 {
    i32::from(c[0]) - i32::from(c[2])
}

/// A plain grey panorama: whatever colour shows came from the light.
fn grey() -> Panorama {
    let pixels = HdrPixels { width: 64, height: 32, rgb: vec![[0.3; 3]; 64 * 32], hdr: false };
    Panorama { id: ItemId(90), name: "grey".into(), ext: "png".into(), file: Arc::default(), pixels: Arc::new(pixels) }
}

/// Light Temperature colours what the lamps light, not the backdrop, a mirror's surroundings or what glows by itself
/// (#227).
#[test]
fn a_warm_light_falls_on_the_bodies_and_leaves_the_picture_alone() {
    let Some(mut r) = device() else { return };
    let glow = Appearance { emission: 1.0, ..look([0.4, 0.4, 0.4], 0.0, 0.1) };
    let mut doc = doc_of(vec![
        (block([-10.0, -10.0, 0.0], [10.0, 10.0, 10.0]), look([0.6, 0.6, 0.6], 0.0, 0.2)),
        (block([20.0, -10.0, 0.0], [40.0, 10.0, 10.0]), glow),
        (block([-40.0, -10.0, 0.0], [-20.0, 10.0, 10.0]), look([0.9, 0.9, 0.9], 1.0, 1.0)),
    ]);
    doc.visual.panoramas.push(grey());
    for environment in [0, shapecraft_doc::BUILTIN_ENVIRONMENTS] {
        doc.visual.environment = environment;
        doc.visual.light_temperature = 6500.0;
        let white = shoot(&mut r, &doc, above(150.0), true);
        doc.visual.light_temperature = 2700.0;
        let warm = shoot(&mut r, &doc, above(150.0), true);
        assert!(warmth(white.of(DVec3::new(0.0, 0.0, 10.0))).abs() < 4);
        assert!(warmth(warm.of(DVec3::new(0.0, 0.0, 10.0))) > 40, "{:?}", warm.of(DVec3::new(0.0, 0.0, 10.0)));
        assert_eq!(white.at(3, 3), warm.at(3, 3), "the backdrop keeps its colour");
        let lamp = DVec3::new(30.0, 0.0, 10.0);
        assert_eq!(white.of(lamp), warm.of(lamp), "what glows keeps its own");
        if environment > 0 {
            let mirror = DVec3::new(-30.0, 0.0, 10.0);
            assert!(warmth(warm.of(mirror)) < warmth(warm.of(DVec3::new(0.0, 0.0, 10.0))) / 2, "the room in a mirror");
        }
    }
}

/// How many pixels are darker than the backdrop, with nothing else in view but shadows.
fn shaded(s: &Shot) -> usize {
    s.px.as_chunks::<4>().0.iter().filter(|c| c[0] < 0xdc - 30).count()
}

/// The floor's shadow shows from above and not from below (#228).
#[test]
fn from_below_the_floor_has_no_shadow() {
    let Some(mut r) = device() else { return };
    // Dark enough shadows, and a body that is itself as bright as the backdrop.
    let glow = Appearance { emission: 1.0, ..look([1.0; 3], 0.0, 0.0) };
    let doc = doc_of(vec![(block([-10.0, -10.0, 0.0], [10.0, 10.0, 20.0]), glow)]);
    assert!(shaded(&shoot(&mut r, &doc, above(150.0), true)) > 500);
    let below = Camera { pitch: -0.5, ..above(150.0) };
    assert_eq!(shaded(&shoot(&mut r, &doc, below, true)), 0);
    let flat = Camera { ortho: 1.0, ..below };
    assert_eq!(shaded(&shoot(&mut r, &doc, flat, true)), 0);
}

/// With the XY plane as the floor, a table under it casts nothing and catches the shadow, and what goes through the plane
/// casts the shadow of its upper part, on its own side (#228).
#[test]
fn only_what_stands_over_the_floor_casts_a_shadow() {
    let Some(mut r) = device() else { return };
    let glow = || Appearance { emission: 1.0, ..look([1.0; 3], 0.0, 0.0) };
    let top = Camera::standard(StandardView::Top, DVec3::ZERO, 250.0);
    let shot = |r: &mut Renderer, bodies: Vec<Mesh>| {
        let mut doc = doc_of(bodies.into_iter().map(|m| (m, glow())).collect());
        doc.visual.ground = Ground::Xy;
        doc.visual.sun_elevation = 45.0;
        shoot(r, &doc, top, true)
    };
    assert_eq!(shaded(&shot(&mut r, vec![block([-10.0, -10.0, -30.0], [10.0, 10.0, 0.0])])), 0, "a table");
    // The light comes from −X at 45°: 20 mm over the floor reaches 20 mm to the right, and what's below reaches nowhere.
    let through = shot(&mut r, vec![block([-10.0, -10.0, -30.0], [10.0, 10.0, 20.0])]);
    let whole = shot(&mut r, vec![block([-10.0, -10.0, 0.0], [10.0, 10.0, 20.0])]);
    assert!(far_off(through.of(DVec3::new(20.0, 0.0, 0.0)), [0xdc; 3]) > 30, "its upper part's shadow");
    let left = through.of(DVec3::new(-35.0, 0.0, 0.0));
    assert!(far_off(left, [0xdc; 3]) < 20, "nothing on the light's side: {left:?}");
    assert!(shaded(&through).abs_diff(shaded(&whole)) < 30, "{} {}", shaded(&through), shaded(&whole));
    // A shadow on the table, seen on its top.
    let doc_bodies = vec![block([-60.0, -40.0, -10.0], [60.0, 40.0, 0.0]), block([-10.0, -10.0, 0.0], [10.0, 10.0, 20.0])];
    let on_table = shot(&mut r, doc_bodies);
    assert!(far_off(on_table.of(DVec3::new(20.0, 0.0, 0.0)), on_table.of(DVec3::new(20.0, 30.0, 0.0))) > 30);
}

/// Over a panorama too, where two shadows lie over one another it's no darker than in either.
#[test]
fn shadows_do_not_add_up() {
    let Some(mut r) = device() else { return };
    let glow = || Appearance { emission: 1.0, ..look([1.0; 3], 0.0, 0.0) };
    let mut doc =
        doc_of(vec![(block([-40.0, -10.0, 30.0], [-20.0, 10.0, 32.0]), glow()), (block([-60.0, -5.0, 50.0], [-40.0, 5.0, 52.0]), glow())]);
    doc.visual.ground = Ground::Xy;
    doc.visual.sun_elevation = 45.0;
    doc.visual.panoramas.push(grey());
    doc.visual.environment = shapecraft_doc::BUILTIN_ENVIRONMENTS;
    let both = shoot(&mut r, &doc, Camera::standard(StandardView::Top, DVec3::ZERO, 300.0), true);
    // Both fall on 0; only the first on y = 8.
    let (two, one) = (both.of(DVec3::new(1.0, 0.0, 0.0)), both.of(DVec3::new(1.0, 8.0, 0.0)));
    let none = both.of(DVec3::new(1.0, 60.0, 0.0));
    assert!(far_off(one, none) > 10 && far_off(one, two) < 6, "{none:?} {one:?} {two:?}");
}

fn checked(tune: impl Fn(&mut Appearance)) -> Document {
    let mut picture = Vec::new();
    for y in 0..64 {
        for x in 0..64 {
            picture.extend(if (x / 32 + y / 32) % 2 == 0 { [200, 60, 60, 255] } else { [60, 60, 200, 255] });
        }
    }
    let mut a = Appearance { texture: Some(ItemId(50)), ..look([0.5; 3], 0.0, 0.3) };
    tune(&mut a);
    let mut doc = doc_of(vec![(block([-20.0, -20.0, 0.0], [20.0, 20.0, 10.0]), a.sanitized().unwrap())]);
    doc.decal_images.push(DecalImage {
        id: ItemId(50),
        name: "p".into(),
        ext: "png".into(),
        material: true,
        sheet: false,
        look: None,
        file: Arc::default(),
        pixels: Arc::new((64, 64, picture)),
    });
    doc
}

fn changed(a: &Shot, b: &Shot) -> usize {
    a.px.as_chunks::<4>().0.iter().zip(b.px.as_chunks::<4>().0).filter(|(a, b)| (0..3).any(|i| a[i].abs_diff(b[i]) > 8)).count()
}

/// Roughness, metalness, opacity and the picture's size along each axis all show on a material made from a picture (#230).
#[test]
fn a_picture_material_answers_to_its_settings() {
    let Some(mut r) = device() else { return };
    let mut shot = |tune: &dyn Fn(&mut Appearance)| shoot(&mut r, &checked(tune), above(120.0), true);
    let plain = shot(&|_| {});
    assert!(changed(&plain, &shot(&|a| a.gloss = 1.0)) > 300, "roughness");
    assert!(changed(&plain, &shot(&|a| a.metal = 1.0)) > 1000, "metalness");
    // The top shows X and Y: Z only changes the sides.
    let top = DVec3::new(-15.0, -5.0, 10.0);
    let (x, z) = (shot(&|a| a.stretch = [0.5, 1.0, 1.0]), shot(&|a| a.stretch = [1.0, 1.0, 0.5]));
    assert!(changed(&plain, &x) > 1000, "stretched along X");
    assert_eq!(plain.of(top), z.of(top), "Z doesn't touch the top");
    assert!(changed(&plain, &z) > 100);
    // See-through, it's still the picture: both colours show, paler.
    let clear = shot(&|a| a.opacity = 0.5);
    let (red, blue) = (clear.of(DVec3::new(-10.0, -10.0, 10.0)), clear.of(DVec3::new(10.0, -10.0, 10.0)));
    assert!(far_off(red, blue) > 40, "{red:?} {blue:?}");
    assert!(changed(&plain, &clear) > 1000);
}

/// While modeling a picture shows its own colours whatever the material's settings.
#[test]
fn a_picture_material_is_plain_while_modeling() {
    let Some(mut r) = device() else { return };
    let a = shoot(&mut r, &checked(|_| {}), above(120.0), false);
    let b = shoot(&mut r, &checked(|a| (a.metal, a.gloss) = (1.0, 1.0)), above(120.0), false);
    assert_eq!(changed(&a, &b), 0);
}

/// Sunlight lights what faces the sun and leaves what's turned away darker, with a highlight that's tighter and brighter on
/// a glossy surface (#228).
#[test]
fn sunlight_lights_the_side_it_comes_from() {
    let Some(mut r) = device() else { return };
    let mut doc = doc_of(vec![(block([-10.0, -10.0, 0.0], [10.0, 10.0, 20.0]), look([0.4, 0.4, 0.4], 0.0, 0.2))]);
    doc.visual.sun_elevation = 30.0;
    let front = |r: &mut Renderer, doc: &Document| shoot(r, doc, Camera::standard(StandardView::Front, DVec3::ZERO, 120.0), true);
    let middle = DVec3::new(0.0, -10.0, 10.0);
    let mut of = |turn: f64, sun: f64| {
        (doc.visual.light_rotation, doc.visual.sunlight) = (turn, sun);
        i32::from(front(&mut r, &doc).of(middle)[0])
    };
    let (without, towards, away) = (of(90.0, 0.0), of(90.0, 1.5), of(-90.0, 1.5));
    assert!(towards > without + 40 && away < without, "{without} {towards} {away}");
}

/// Something in focus never colours what's blurred behind it, and what's blurred reaches past its outline by no more than
/// its own blur, wherever the outline falls on the pixels (#229).
#[test]
fn blur_stays_off_sharp_edges() {
    let Some(mut r) = device() else { return };
    for step in 0..12 {
        // A pixel is about 0.33 wide there: over three of them.
        blur_beside(&mut r, 6.0 + step as f32 * 0.09);
    }
}

fn blur_beside(r: &mut Renderer, side: f32) {
    let red = || Appearance { emission: 1.0, ..look([1.0, 0.0, 0.0], 0.0, 0.0) };
    let blue = || Appearance { emission: 1.0, ..look([0.0, 0.0, 1.0], 0.0, 0.0) };
    // A red post before a blue wall.
    let mut doc =
        doc_of(vec![(block([-6.0, -40.0, -60.0], [side, -36.0, 60.0]), red()), (block([-90.0, 60.0, -60.0], [90.0, 64.0, 60.0]), blue())]);
    doc.visual.ground = Ground::Off;
    let camera = Camera { ortho: 0.0, ..Camera::standard(StandardView::Front, DVec3::ZERO, 150.0) };
    let still = shoot(r, &doc, camera, true);
    (doc.visual.aperture, doc.visual.blur) = (1.4, 2.0);
    doc.visual.focus = Some(DVec3::new(0.0, -40.0, 0.0));
    let post = shoot(r, &doc, camera, true);
    if changed(&still, &post) == 0 {
        eprintln!("no depth of field on this device");
        return;
    }
    let y = SIZE.1 / 2;
    let edge = still.seen(DVec3::new(f64::from(side), -40.0, 0.0)).0;
    for x in edge + 3..edge + 40 {
        let c = post.at(x, y);
        // Under 2 % of its light: the post's smoothed outline.
        assert!(c[0] < 40, "{side}: {} pixels off the sharp post: {c:?}", x - edge);
    }
    for x in edge - 10..edge - 2 {
        assert_eq!(post.at(x, y), still.at(x, y), "the post stays sharp");
    }
    // The other way round the post's edge is soft.
    doc.visual.focus = Some(DVec3::new(0.0, 60.0, 0.0));
    let wall = shoot(r, &doc, camera, true);
    let soft = (edge - 6..edge + 6).filter(|x| (20..235).contains(&wall.at(*x, y)[0])).count();
    assert!(soft > 5, "{soft} soft pixels");
    assert_eq!(wall.at(edge + 60, y), still.at(edge + 60, y), "the wall stays sharp away from it");
}

/// Placeable scene lights (Panel, Spotlight, Tubelight, Bulb) illuminate the model with their colour and beam shape.
#[test]
fn placed_lights_illuminate_and_color_the_model() {
    let Some(mut r) = device() else { return };
    let mut doc = doc_of(vec![(block([-40.0, -40.0, 0.0], [40.0, 40.0, 10.0]), look([0.7, 0.7, 0.7], 0.0, 0.2))]);
    doc.visual.environment = 0;
    doc.visual.light_intensity = 0.02;
    doc.visual.sunlight = 0.0;
    let cam = Camera::standard(StandardView::Top, DVec3::new(0.0, 0.0, 10.0), 160.0);
    let dark = shoot(&mut r, &doc, cam, true);
    let dark_mid = dark.of(DVec3::new(0.0, 0.0, 10.0));

    // Warm Panel light directly above the centre.
    let mut panel = shapecraft_doc::SceneLight::new(
        ItemId(10),
        "Key Panel".into(),
        shapecraft_doc::LightKind::Panel,
        DVec3::new(0.0, 0.0, 75.0),
        DVec3::new(0.0, 0.0, 10.0),
        80.0,
    );
    panel.intensity = 1400.0;
    panel.kelvin = Some(2600.0);
    panel.color = shapecraft_doc::kelvin_to_srgb(2600.0);
    doc.lights = vec![panel];
    let lit_panel = shoot(&mut r, &doc, cam, true);
    let p_mid = lit_panel.of(DVec3::new(0.0, 0.0, 10.0));
    assert!(p_mid[0] > dark_mid[0].saturating_add(35), "panel brightened: dark={dark_mid:?} lit={p_mid:?}");
    assert!(warmth(p_mid) > 25, "warm kelvin tinted panel: {p_mid:?}");

    // Tight cool Spotlight aimed at centre: centre is lit, outer corner stays dim.
    let mut spot = shapecraft_doc::SceneLight::new(
        ItemId(11),
        "Tight Spot".into(),
        shapecraft_doc::LightKind::Spot,
        DVec3::new(0.0, 0.0, 70.0),
        DVec3::new(0.0, 0.0, 10.0),
        80.0,
    );
    spot.intensity = 2200.0;
    spot.spread = 24.0;
    spot.softness = 0.15;
    spot.kelvin = Some(9000.0);
    spot.color = shapecraft_doc::kelvin_to_srgb(9000.0);
    doc.lights = vec![spot];
    let lit_spot = shoot(&mut r, &doc, cam, true);
    let s_mid = lit_spot.of(DVec3::new(0.0, 0.0, 10.0));
    let s_corner = lit_spot.of(DVec3::new(35.0, 35.0, 10.0));
    assert!(s_mid[2] > s_corner[2].saturating_add(30), "spot cone concentrated: mid={s_mid:?} corner={s_corner:?}");

    // Tube and Bulb also illuminate visibly.
    for kind in [shapecraft_doc::LightKind::Tube, shapecraft_doc::LightKind::Bulb] {
        let mut l =
            shapecraft_doc::SceneLight::new(ItemId(12), "Light".into(), kind, DVec3::new(0.0, 0.0, 65.0), DVec3::new(0.0, 0.0, 10.0), 80.0);
        l.intensity = 1500.0;
        doc.lights = vec![l];
        let shot = shoot(&mut r, &doc, cam, true);
        let c = shot.of(DVec3::new(0.0, 0.0, 10.0));
        assert!(c[0] > dark_mid[0].saturating_add(25), "{kind:?} brightened: dark={dark_mid:?} lit={c:?}");
    }
}

/// Real body-to-body soft shadow mapping works for both Sunlight and placed shadow-casting Spotlights.
#[test]
fn real_body_to_body_shadows_from_sun_and_spotlight() {
    let Some(mut r) = device() else { return };
    let mat = look([0.75, 0.75, 0.75], 0.0, 0.15);
    let mut doc =
        doc_of(vec![(block([-70.0, -50.0, 0.0], [70.0, 50.0, 5.0]), mat.clone()), (block([-12.0, -12.0, 5.0], [12.0, 12.0, 45.0]), mat)]);
    doc.visual.environment = 0;
    doc.visual.light_intensity = 0.06;
    doc.visual.ground = Ground::Off;
    let cam = Camera::standard(StandardView::Top, DVec3::new(0.0, 0.0, 5.0), 220.0);

    // 1) Sun shadow onto receiver slab.
    doc.visual.sunlight = 2.0;
    doc.visual.sun_elevation = 45.0;
    doc.visual.light_rotation = 0.0;
    doc.visual.object_shadow = true;
    let sun_shot = shoot(&mut r, &doc, cam, true);
    // Sun comes from -X at 45° → pillar (height 40) casts shadow onto +X on slab top (z=5).
    let in_sun_shadow = sun_shot.of(DVec3::new(26.0, 0.0, 5.0));
    let lit_sun = sun_shot.of(DVec3::new(26.0, 36.0, 5.0));
    assert!(lit_sun[0] > in_sun_shadow[0].saturating_add(25), "sun shadow cast onto slab: lit={lit_sun:?} shadow={in_sun_shadow:?}");

    // 2) Shadow-casting Spotlight onto receiver slab (sunlight off).
    doc.visual.sunlight = 0.0;
    let mut spot = shapecraft_doc::SceneLight::new(
        ItemId(20),
        "Key Spot".into(),
        shapecraft_doc::LightKind::Spot,
        DVec3::new(-90.0, 0.0, 85.0),
        DVec3::new(0.0, 0.0, 15.0),
        120.0,
    );
    spot.intensity = 4000.0;
    spot.spread = 80.0;
    spot.softness = 0.2;
    spot.cast_shadows = true;
    doc.lights = vec![spot];
    let spot_shot = shoot(&mut r, &doc, cam, true);
    let in_spot_shadow = spot_shot.of(DVec3::new(28.0, 0.0, 5.0));
    let lit_spot = spot_shot.of(DVec3::new(28.0, 32.0, 5.0));
    assert!(lit_spot[0] > in_spot_shadow[0].saturating_add(20), "spot shadow cast onto slab: lit={lit_spot:?} shadow={in_spot_shadow:?}");
}

/// Volumetric Fog (Global & Zone) and Soft Bloom visibly affect rendered pixels cleanly.
#[test]
fn volumetric_fog_and_soft_bloom_affect_pixels_cleanly() {
    let Some(mut r) = device() else { return };
    let glow = Appearance { emission: 2.2, ..look([1.0, 0.95, 0.85], 0.0, 0.1) };
    let mut doc = doc_of(vec![(block([-12.0, -12.0, 0.0], [12.0, 12.0, 24.0]), glow)]);
    doc.visual.environment = 0;
    doc.visual.ground = Ground::Off;
    let cam = Camera::standard(StandardView::Front, DVec3::new(0.0, 0.0, 12.0), 160.0);

    // Baseline (no bloom, no fog).
    let base = shoot(&mut r, &doc, cam, true);
    let edge_x = base.seen(DVec3::new(12.0, 0.0, 12.0)).0;
    let mid_y = SIZE.1 / 2;

    // Soft Bloom: creates a soft halo just outside the bright emissive block.
    doc.visual.bloom = 0.9;
    let bloomed = shoot(&mut r, &doc, cam, true);
    let halo_base = base.at(edge_x + 6, mid_y);
    let halo_bloom = bloomed.at(edge_x + 6, mid_y);
    assert!(
        halo_bloom[0] > halo_base[0].saturating_add(6),
        "bloom adds soft halo outside bright body: base={halo_base:?} bloom={halo_bloom:?}"
    );

    // Volumetric Fog (Global & Zone): tints scene smoothly toward fog colour.
    doc.visual.bloom = 0.0;
    doc.visual.fog.enabled = true;
    doc.visual.fog.mode = shapecraft_doc::FogMode::Global;
    doc.visual.fog.density = 0.85;
    doc.visual.fog.color = [0.4, 0.65, 1.0];
    let fog_global = shoot(&mut r, &doc, cam, true);
    assert!(changed(&base, &fog_global) > 1000, "global fog visibly transforms frame");

    doc.visual.fog.mode = shapecraft_doc::FogMode::Zone;
    doc.visual.fog.box_size = 2.5;
    let fog_zone = shoot(&mut r, &doc, cam, true);
    assert!(changed(&base, &fog_zone) > 100, "zone fog visibly affects model volume");
}

/// Non-destructive animated poses transform a body on the GPU without mutating the document's geometry.
#[test]
fn non_destructive_animated_poses_move_body_without_mutating_doc() {
    let Some(mut r) = device() else { return };
    let red = Appearance { emission: 1.0, ..look([0.95, 0.15, 0.15], 0.0, 0.0) };
    let mut doc = doc_of(vec![(block([-10.0, -10.0, 0.0], [10.0, 10.0, 20.0]), red)]);
    doc.visual.ground = Ground::Off;
    let cam = Camera::standard(StandardView::Front, DVec3::new(0.0, 0.0, 10.0), 180.0);

    let rest = shoot(&mut r, &doc, cam, true);
    let origin_rest = rest.of(DVec3::new(0.0, 0.0, 10.0));
    let shifted_rest = rest.of(DVec3::new(40.0, 0.0, 10.0));
    assert!(origin_rest[0] > 180 && origin_rest[2] < 80, "at rest, block is at origin: {origin_rest:?}");
    assert!(far_off(shifted_rest, [0xdc; 3]) < 15, "at rest, shifted spot is backdrop: {shifted_rest:?}");

    r.poses = vec![(ItemId(1), glam::Mat4::from_translation(glam::Vec3::new(40.0, 0.0, 0.0)), 1.0, true)];
    let moved = shoot(&mut r, &doc, cam, true);
    r.poses.clear();
    let origin_moved = moved.of(DVec3::new(0.0, 0.0, 10.0));
    let shifted_moved = moved.of(DVec3::new(40.0, 0.0, 10.0));
    assert!(far_off(origin_moved, [0xdc; 3]) < 15, "animated, origin is now backdrop: {origin_moved:?}");
    assert!(shifted_moved[0] > 180 && shifted_moved[2] < 80, "animated, block is at +40 X: {shifted_moved:?}");
    // Document geometry untouched.
    assert_eq!(doc.bodies[0].mesh.positions[0], [-10.0, -10.0, 0.0]);
}
