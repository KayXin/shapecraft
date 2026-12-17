#include "fault.hpp"

#include <BRepCheck_Analyzer.hxx>
#include <BRepCheck_Result.hxx>
#include <cstdlib>
#include <cstdio>
// Exact boundary representations to and from OCCT shapes. The stream layout is documented in
// crates/kernel/src/brep.rs (`flat::encode`). Every entry point is wrapped like the rest of the shim.

#include <cmath>
#include <cstdint>
#include <functional>
#include <chrono>
#include <map>
#include <string>
#include <type_traits>
#include <vector>

#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepGProp.hxx>
#include <BRepLib.hxx>
#include <BRepTools.hxx>
#include <BRepTools_WireExplorer.hxx>
#include <BRep_Builder.hxx>
#include <BRep_Tool.hxx>
#include <Geom_Surface.hxx>
#include <GProp_GProps.hxx>
#include <Geom2d_BSplineCurve.hxx>
#include <Bnd_Box.hxx>
#include <BRepBndLib.hxx>
#include <GeomAPI_Interpolate.hxx>
#include <GeomAdaptor_Surface.hxx>
#include <GeomConvert.hxx>
#include <GeomConvert_ApproxCurve.hxx>
#include <GeomConvert_ApproxSurface.hxx>
#include <Geom_BSplineCurve.hxx>
#include <Geom_BSplineSurface.hxx>
#include <Geom_Circle.hxx>
#include <Geom_ConicalSurface.hxx>
#include <Geom_CylindricalSurface.hxx>
#include <Geom_Ellipse.hxx>
#include <Geom_Line.hxx>
#include <Geom_OffsetSurface.hxx>
#include <Geom_Plane.hxx>
#include <Geom_RectangularTrimmedSurface.hxx>
#include <Geom_SphericalSurface.hxx>
#include <Geom_SurfaceOfLinearExtrusion.hxx>
#include <Geom_SurfaceOfRevolution.hxx>
#include <Geom_ToroidalSurface.hxx>
#include <Geom_TrimmedCurve.hxx>
#include <GeomAdaptor_Curve.hxx>
#include <Precision.hxx>
#include <gp_Cone.hxx>
#include <gp_Cylinder.hxx>
#include <gp_Sphere.hxx>
#include <gp_Torus.hxx>
#include <gp_Lin.hxx>
#include <gp_Circ.hxx>
#include <gp_Elips.hxx>
#include <algorithm>
#include <ShapeBuild_ReShape.hxx>
#include <Geom2d_Line.hxx>
#include <TopTools_MapOfShape.hxx>
#include <gp_Dir2d.hxx>
#include <ShapeFix_Shape.hxx>
#include <StepData_Factors.hxx>
#include <StepData_StepModel.hxx>
#include <StepGeom_Circle.hxx>
#include <StepGeom_OffsetSurface.hxx>
#include <StepGeom_SurfaceOfRevolution.hxx>
#include <StepGeom_ToroidalSurface.hxx>
#include <StepShape_FaceSurface.hxx>
#include <StepToGeom.hxx>
#include <gp.hxx>
#include <StepGeom_CartesianPoint.hxx>
#include <StepShape_VertexPoint.hxx>
#include <StepShape_Edge.hxx>
#include <StepShape_FaceBound.hxx>
#include <StepShape_OrientedEdge.hxx>
#include <StepShape_EdgeLoop.hxx>
#include <GeomToStep_MakeSurface.hxx>
#include <GeomAPI_ProjectPointOnCurve.hxx>
#include <GeomAPI_ProjectPointOnSurf.hxx>
#include <Geom2dAPI_ProjectPointOnCurve.hxx>
#include <Geom2dAPI_Interpolate.hxx>
#include <TColStd_HArray1OfReal.hxx>
#include <TColgp_HArray1OfPnt2d.hxx>
#include <Standard_Failure.hxx>
#include <TColStd_Array1OfInteger.hxx>
#include <TColStd_Array1OfReal.hxx>
#include <TColStd_Array2OfReal.hxx>
#include <TColStd_HArray1OfBoolean.hxx>
#include <TColgp_Array1OfPnt.hxx>
#include <TColgp_Array1OfPnt2d.hxx>
#include <TColgp_Array2OfPnt.hxx>
#include <TColgp_HArray1OfPnt.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopTools_IndexedMapOfShape.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Compound.hxx>
#include <TopoDS_Face.hxx>
#include <TopoDS_Shell.hxx>
#include <TopoDS_Solid.hxx>
#include <TopoDS_Wire.hxx>
#include <gp_Ax1.hxx>
#include <gp_Ax2.hxx>
#include <gp_Ax3.hxx>

struct SkShape {
  TopoDS_Shape shape;
};

// From shim.cpp.
int sk_fail_external(const char* msg);
void sk_quiet_external();

namespace {

struct Bad {
  std::string why;
};

// A homogeneous pole: the position relative to a local anchor, times the weight, and the weight.
struct H4 {
  double x[4];
};

static double binom(int n, int k) {
  if (k < 0 || k > n) return 0;
  double r = 1;
  for (int i = 0; i < k; ++i) r = r * (n - i) / (i + 1);
  return r;
}

// Bernstein coefficients of the product of two polynomials given by their coefficients.
static std::vector<double> bern_mul(const std::vector<double>& f, const std::vector<double>& g) {
  std::vector<double> out(f.size() + g.size() - 1, 0.0);
  const int p = int(f.size()) - 1, q = int(g.size()) - 1;
  for (int i = 0; i <= p; ++i)
    for (int j = 0; j <= q; ++j) out[i + j] += binom(p, i) * binom(q, j) / binom(p + q, i + j) * f[i] * g[j];
  return out;
}

// Insert a knot once (Boehm).
static void insert_knot(std::vector<H4>& cp, int q, std::vector<double>& flat, double t) {
  const size_t np = cp.size();
  size_t k = 0;
  while (k + 1 < flat.size() && flat[k + 1] <= t) ++k;
  const size_t s = size_t(std::count(flat.begin(), flat.end(), t));
  std::vector<H4> out(np + 1);
  for (size_t i = 0; i <= k - size_t(q); ++i) out[i] = cp[i];
  for (size_t i = k - size_t(q) + 1; i <= k - s; ++i) {
    const double a = (t - flat[i]) / (flat[i + size_t(q)] - flat[i]);
    for (int c = 0; c < 4; ++c) out[i].x[c] = a * cp[i].x[c] + (1 - a) * cp[i - 1].x[c];
  }
  for (size_t i = k - s + 1; i <= np; ++i) out[i] = cp[i - 1];
  flat.insert(flat.begin() + long(k) + 1, t);
  cp = std::move(out);
}

// A pole row of the surface (degree q over the given knots) split at every interior knot: the Bézier
// coefficients of each segment, in order.
static std::vector<std::vector<H4>> bezier_split(std::vector<H4> row, int q, const std::vector<double>& knots, const std::vector<int>& mults) {
  std::vector<double> flat;
  for (int k = 0; k < int(knots.size()); ++k)
    for (int m = 0; m < mults[k]; ++m) flat.push_back(knots[k]);
  for (int k = 1; k + 1 < int(knots.size()); ++k)
    while (size_t(std::count(flat.begin(), flat.end(), knots[k])) < size_t(q)) insert_knot(row, q, flat, knots[k]);
  std::vector<std::vector<H4>> out;
  for (size_t at = 0; at + size_t(q) + 1 <= row.size(); at += size_t(q)) out.emplace_back(row.begin() + long(at), row.begin() + long(at + size_t(q)) + 1);
  return out;
}

// The tangent planes on both sides of a C0 knot line carry on when, on every Bézier segment of that
// line, the two sides' normal-numerator polynomials are parallel — their cross products vanish,
// Bernstein coefficient by coefficient, so along the whole segment and not just where sampled — and
// equally directed, their dot reading non-negative off its own coefficients. The line may run
// through several Bézier segments (a sweep whose profile has several pieces, or whose knots are
// nowhere at the ends); the single-segment proportionality this check used before refused those
// outright. The construction is homogeneous (position relative to a pole on the line, times the
// weight), so a model far from the origin is judged the same.
static bool tangent_joins(const Handle(Geom_BSplineSurface)& s) {
  if (s->IsUPeriodic() || s->IsVPeriodic()) return false;
  for (int dir = 0; dir < 2; ++dir) {
    const bool v = dir == 1;
    const int deg = v ? s->VDegree() : s->UDegree();
    const int nk = v ? s->NbVKnots() : s->NbUKnots();
    const int np = v ? s->NbVPoles() : s->NbUPoles();
    const int q = v ? s->UDegree() : s->VDegree();
    const int rows = v ? s->NbUPoles() : s->NbVPoles();
    auto mult = [&](int k) { return v ? s->VMultiplicity(k) : s->UMultiplicity(k); };
    auto knot = [&](int k) { return v ? s->VKnot(k) : s->UKnot(k); };
    auto line_mult = [&](int k) { return v ? s->UMultiplicity(k) : s->VMultiplicity(k); };
    auto line_knot = [&](int k) { return v ? s->UKnot(k) : s->VKnot(k); };
    const int nk_line = v ? s->NbUKnots() : s->NbVKnots();
    if (mult(1) != deg + 1 || mult(nk) != deg + 1) return false;
    if (q > 25 || deg > 25) return false;
    // The segment split below inserts knots into a clamped row (ends of multiplicity q + 1); anything else would
    // index before the row's start, so it keeps being refused.
    if (nk_line < 2 || line_mult(1) != q + 1 || line_mult(nk_line) != q + 1) return false;
    // The line's own knots: the other direction's, whose Bézier segments the proof walks.
    std::vector<double> aknots;
    std::vector<int> amults;
    for (int kk = 1; kk <= nk_line; ++kk) {
      aknots.push_back(line_knot(kk));
      amults.push_back(line_mult(kk));
    }
    int at = 1;
    for (int k = 2; k < nk; ++k) {
      at += mult(k);
      if (mult(k) < deg) continue;
      if (mult(k) != deg || at <= 1 || at >= np) {
        return false;
      }
      const double dl = knot(k) - knot(k - 1), dr = knot(k + 1) - knot(k);
      if (!(dl > 0 && dr > 0)) {
        return false;
      }
      const gp_Pnt anchor = v ? s->Pole(1, at) : s->Pole(at, 1);
      auto h = [&](int r1, int i, int c) {
        const gp_Pnt p = v ? s->Pole(r1, i) : s->Pole(i, r1);
        const double w = v ? s->Weight(r1, i) : s->Weight(i, r1);
        return c == 3 ? w : (p.Coord(c + 1) - anchor.Coord(c + 1)) * w;
      };
      // The three across-the-join pole rows, as polynomials of the line's parameter, split into
      // their Bézier segments.
      const size_t rn = size_t(rows);
      std::vector<H4> r0(rn);
      std::vector<H4> r1(rn);
      std::vector<H4> r2(rn);
      for (int i = 1; i <= rows; ++i)
        for (int c = 0; c < 4; ++c) {
          if (!(h(i, at - 1, 3) > 0 && h(i, at, 3) > 0 && h(i, at + 1, 3) > 0)) return false;
          r0[size_t(i) - 1].x[c] = h(i, at - 1, c);
          r1[size_t(i) - 1].x[c] = h(i, at, c);
          r2[size_t(i) - 1].x[c] = h(i, at + 1, c);
        }
      const auto b0 = bezier_split(r0, q, aknots, amults);
      const auto b1 = bezier_split(r1, q, aknots, amults);
      const auto b2 = bezier_split(r2, q, aknots, amults);
      for (size_t seg = 0; seg < b1.size(); ++seg) {
        // On this segment: the two one-sided u-derivatives (degree q) and the line's own v-derivative
        // (degree q - 1, coefficients from the shared row's differences; its span scale drops out of
        // the parallel test, which is blind to a positive rescaling of either factor).
        const size_t nc = b1[seg].size();
        std::vector<H4> dle(nc), dre(nc), dv(nc > 0 ? nc - 1 : 0);
        for (size_t i = 0; i < nc; ++i)
          for (int c = 0; c < 4; ++c) {
            dle[i].x[c] = (b1[seg][i].x[c] - b0[seg][i].x[c]) / dl;
            dre[i].x[c] = (b2[seg][i].x[c] - b1[seg][i].x[c]) / dr;
            if (!std::isfinite(dle[i].x[c]) || !std::isfinite(dre[i].x[c])) {
              return false;
            }
            if (i + 1 < nc) dv[i].x[c] = double(q) * (b1[seg][size_t(i) + 1].x[c] - b1[seg][i].x[c]);
          }
        // The normals' numerators on the segment: cross of each u-derivative with the line's
        // v-derivative, component by component (degree 2q - 1; the weights only scale, so the xyz
        // parts carry the direction).
        const int dn = 2 * q - 1;
        std::vector<std::vector<double>> A(3, std::vector<double>(size_t(dn) + 1)), B(3, std::vector<double>(size_t(dn) + 1));
        double scale = 0;
        for (int c = 0; c < 3; ++c) {
          const int c1 = (c + 1) % 3, c2 = (c + 2) % 3;
          for (int i = 0; i < q + 1; ++i)
            for (int j = 0; j < q; ++j) {
              const double f = binom(q, i) * binom(q - 1, j) / binom(dn, i + j);
              const size_t k = size_t(i + j);
              A[c][k] += f * (dle[size_t(i)].x[c1] * dv[size_t(j)].x[c2] - dle[size_t(i)].x[c2] * dv[size_t(j)].x[c1]);
              B[c][k] += f * (dre[size_t(i)].x[c1] * dv[size_t(j)].x[c2] - dre[size_t(i)].x[c2] * dv[size_t(j)].x[c1]);
            }
          for (int k = 0; k <= dn; ++k) {
            if (!std::isfinite(A[c][size_t(k)]) || !std::isfinite(B[c][size_t(k)])) {
              return false;
            }
            scale = std::max(scale, std::max(std::abs(A[c][size_t(k)]), std::abs(B[c][size_t(k)])));
          }
        }
        if (!(scale > 0)) {
          return false;
        }
        // Parallel: the cross product of the two numerators vanishes identically. Equally directed:
        // their dot's Bernstein coefficients read non-negative, and not all of it zero.
        const int dd = 2 * dn;
        std::vector<double> dot(size_t(dd) + 1, 0.0);
        for (int c = 0; c < 3; ++c) {
          const auto cx = bern_mul(A[(c + 1) % 3], B[(c + 2) % 3]);
          const auto cy = bern_mul(A[(c + 2) % 3], B[(c + 1) % 3]);
          for (int k = 0; k <= dd; ++k) {
            const double w = cx[size_t(k)] - cy[size_t(k)];
            if (!std::isfinite(w) || std::abs(w) > 1e-6 * scale) {
              return false;
            }
          }
          const auto d = bern_mul(A[c], B[c]);
          for (int k = 0; k <= dd; ++k) dot[size_t(k)] += d[size_t(k)];
        }
        double dscale = 0, top = 0;
        for (int k = 0; k <= dd; ++k) {
          if (!std::isfinite(dot[size_t(k)])) return false;
          dscale = std::max(dscale, std::abs(dot[size_t(k)]));
          top = std::max(top, dot[size_t(k)]);
        }
        if (!(dscale > 0) || top < 1e-9 * dscale) {
          return false;
        }
        for (int k = 0; k <= dd; ++k)
          if (dot[size_t(k)] < -1e-9 * dscale) {
            return false;
          }
      }
    }
  }
  return true;
}

// The proof tangent_joins replaced, kept for what it accepts and the broader one doesn't (a sweep whose pole rows
// aren't clamped at the ends of the line). A surface whose normal carries on across each knot of full multiplicity (a sweep carried on by a straight piece
// has one: the same direction on both sides, at a different speed, so OCCT calls it C0). Only where the other
// direction is one Bézier piece (a swept arc), so the proof is exact: along the knot line the numerator of each
// side's rational derivative is a polynomial of twice that degree, and the two sides' Bernstein coefficients must
// agree up to one positive factor, which holds along the whole line and not just where sampled.
static bool tangent_joins_single(const Handle(Geom_BSplineSurface)& s) {
  if (s->IsUPeriodic() || s->IsVPeriodic()) return false;
  for (int dir = 0; dir < 2; ++dir) {
    const bool v = dir == 1;
    const int deg = v ? s->VDegree() : s->UDegree();
    const int nk = v ? s->NbVKnots() : s->NbUKnots();
    const int np = v ? s->NbVPoles() : s->NbUPoles();
    const int q = v ? s->UDegree() : s->VDegree();
    const int rows = v ? s->NbUPoles() : s->NbVPoles();
    auto mult = [&](int k) { return v ? s->VMultiplicity(k) : s->UMultiplicity(k); };
    auto knot = [&](int k) { return v ? s->VKnot(k) : s->UKnot(k); };
    if (mult(1) != deg + 1 || mult(nk) != deg + 1) return false;
    int at = 1;
    for (int k = 2; k < nk; ++k) {
      at += mult(k);
      if (mult(k) < deg) continue;
      if (mult(k) != deg || at <= 1 || at >= np || rows != q + 1 || q > 25) return false;
      const double dl = knot(k) - knot(k - 1), dr = knot(k + 1) - knot(k);
      if (!(dl > 0 && dr > 0)) return false;
      // Relative to a pole on the knot line, so a model far from the origin is judged the same.
      const gp_Pnt anchor = v ? s->Pole(1, at) : s->Pole(at, 1);
      auto h = [&](int row, int i, int c) {
        const gp_Pnt p = v ? s->Pole(row, i) : s->Pole(i, row);
        const double w = v ? s->Weight(row, i) : s->Weight(i, row);
        return c == 3 ? w : (p.Coord(c + 1) - anchor.Coord(c + 1)) * w;
      };
      const size_t n = size_t(rows);
      std::vector<double> on(n * 4), left(n * 4), right(n * 4);
      for (size_t row = 0; row < n; ++row)
        for (size_t c = 0; c < 4; ++c) {
          const int r1 = int(row) + 1, ci = int(c);
          if (!(h(r1, at, 3) > 0 && h(r1, at - 1, 3) > 0 && h(r1, at + 1, 3) > 0)) return false;
          on[row * 4 + c] = h(r1, at, ci);
          left[row * 4 + c] = (h(r1, at, ci) - h(r1, at - 1, ci)) / dl;
          right[row * 4 + c] = (h(r1, at + 1, ci) - h(r1, at, ci)) / dr;
        }
      std::vector<double> choose(size_t(2 * q + 1) * size_t(2 * q + 1), 0.0);
      auto bin = [&](int a, int b) -> double& { return choose[size_t(a) * size_t(2 * q + 1) + size_t(b)]; };
      for (int a = 0; a <= 2 * q; ++a) {
        bin(a, 0) = 1;
        for (int b = 1; b <= a; ++b) bin(a, b) = bin(a - 1, b - 1) + (b < a ? bin(a - 1, b) : 0.0);
      }
      // Bernstein coefficients (degree 2q) of `side_xyz * w - side_w * xyz` along the knot line.
      auto numerator = [&](const std::vector<double>& side) {
        std::vector<double> out(size_t(2 * q + 1) * 3, 0.0);
        for (int i = 0; i <= q; ++i)
          for (int j = 0; j <= q; ++j) {
            const double f = bin(q, i) * bin(q, j) / bin(2 * q, i + j);
            for (size_t c = 0; c < 3; ++c)
              out[size_t(i + j) * 3 + c] += f * (side[size_t(i) * 4 + c] * on[size_t(j) * 4 + 3] - side[size_t(i) * 4 + 3] * on[size_t(j) * 4 + c]);
          }
        return out;
      };
      const std::vector<double> nl = numerator(left), nr = numerator(right);
      double lr = 0, rr = 0, scale = 0;
      for (size_t i = 0; i < nl.size(); ++i) {
        if (!std::isfinite(nl[i]) || !std::isfinite(nr[i])) return false;
        lr += nl[i] * nr[i];
        rr += nr[i] * nr[i];
        scale = std::max(scale, std::abs(nl[i]));
      }
      const double factor = lr / rr;
      if (!(rr > 0 && scale > 0) || !std::isfinite(factor) || !(factor > 0)) return false;
      for (size_t i = 0; i < nl.size(); ++i)
        if (!(std::abs(nl[i] - factor * nr[i]) <= 1e-9 * scale)) return false;
    }
  }
  return true;
}

// Prove C1 across each V join for a ruled rational surface. In homogeneous
// coordinates the numerator of the difference of the two rational V
// derivatives is quadratic in U. Its three Bernstein coefficients bound the
// difference over the entire U interval, not just a set of sampled normals.
// A copy of `s` with every C0 join taken out (each interior knot of full multiplicity lowered to degree - 1), when
// that changes the surface by no more than 1e-7: the join was smooth, only written as C0. Null when a join is a real
// crease (or anything fails).
static Handle(Geom_BSplineSurface) without_c0_knots(const Handle(Geom_BSplineSurface)& s) {
  try {
    Handle(Geom_BSplineSurface) c = Handle(Geom_BSplineSurface)::DownCast(s->Copy());
    for (int dir = 0; dir < 2; ++dir) {
      const bool v = dir == 1;
      const int deg = v ? c->VDegree() : c->UDegree();
      if (deg < 1) return nullptr;
      // Walk from the end so indices stay valid when a knot goes.
      for (int k = (v ? c->NbVKnots() : c->NbUKnots()) - 1; k >= 2; --k) {
        const int m = v ? c->VMultiplicity(k) : c->UMultiplicity(k);
        if (m < deg) continue;
        const bool done = v ? c->RemoveVKnot(k, deg - 1, 1e-7) : c->RemoveUKnot(k, deg - 1, 1e-7);
        if (!done) return nullptr;
      }
      if (c->IsUPeriodic() && !v && c->UMultiplicity(1) >= deg) {
        if (!c->RemoveUKnot(1, deg - 1, 1e-7)) return nullptr;
      }
      if (c->IsVPeriodic() && v && c->VMultiplicity(1) >= deg) {
        if (!c->RemoveVKnot(1, deg - 1, 1e-7)) return nullptr;
      }
    }
    if (c->Continuity() == GeomAbs_C0) return nullptr;
    return c;
  } catch (Standard_Failure&) {
    return nullptr;
  }
}

// An offset of a surface with a real crease, as an ordinary B-spline within 5 µm (null if none can be had). Each side
// of the crease follows its own normal.
// Whether a creased offset is built as itself instead (a second try, for a body whose edges won't lie on the
// approximation).
static thread_local int g_creased_mode = 0;  // 0: fitted B-spline, 1: the offset itself, 2: refused
// The creased offsets made for the body being built, to check the faces on them afterwards.
static thread_local std::vector<Handle(Geom_Surface)> g_creased;

// A fit of a surface that runs round into itself only nearly meets its own start, and ends there: an edge the file
// takes on past it would run off along the fit's last piece. The two end rows become one, and the fit goes round too.
static void close_up(const Handle(Geom_BSplineSurface)& fit, bool u, bool v) {
  if (fit->IsURational() || fit->IsVRational()) return;
  const int nu = fit->NbUPoles(), nv = fit->NbVPoles();
  if (u) {
    for (int j = 1; j <= nv; ++j) {
      const gp_Pnt m((fit->Pole(1, j).XYZ() + fit->Pole(nu, j).XYZ()) * 0.5);
      fit->SetPole(1, j, m);
      fit->SetPole(nu, j, m);
    }
  }
  if (v) {
    for (int i = 1; i <= nu; ++i) {
      const gp_Pnt m((fit->Pole(i, 1).XYZ() + fit->Pole(i, nv).XYZ()) * 0.5);
      fit->SetPole(i, 1, m);
      fit->SetPole(i, nv, m);
    }
  }
  if (u) fit->SetUPeriodic();
  if (v) fit->SetVPeriodic();
}

static Handle(Geom_Surface) approx_offset(const Handle(Geom_Surface)& base, double distance) {
  if (g_creased_mode == 2) return Handle(Geom_Surface)();
  Handle(Geom_OffsetSurface) off = new Geom_OffsetSurface(base, distance, Standard_True);
  if (g_creased_mode == 1) {
    g_creased.push_back(off);
    return off;
  }
  GeomConvert_ApproxSurface approx(off, 0.005, GeomAbs_C0, GeomAbs_C0, 5, 5, 1000, 0);
  // A failed fit can come back with poles flung far off (a face of 10^81 mm² that the mesher never finished): only a
  // fit within 0.05 mm everywhere, checked again on a grid, is used.
  if (!approx.HasResult() || !approx.IsDone() || approx.MaxError() > 0.05) return Handle(Geom_Surface)();
  Handle(Geom_BSplineSurface) fit = approx.Surface();
  if (fit.IsNull()) return Handle(Geom_Surface)();
  double u0, u1, v0, v1;
  off->Bounds(u0, u1, v0, v1);
  Bnd_Box seen;
  for (int i = 0; i <= 16; ++i) {
    for (int j = 0; j <= 16; ++j) {
      const double u = u0 + (u1 - u0) * i / 16.0, v = v0 + (v1 - v0) * j / 16.0;
      gp_Pnt want;
      try {
        want = off->Value(u, v);
      } catch (Standard_Failure&) {
        continue;
      }
      seen.Add(want);
      if (fit->Value(u, v).Distance(want) > 0.05) return Handle(Geom_Surface)();
    }
  }
  // The surface lies within its poles: every pole near the offset (by a fifth of its size) keeps it from bulging
  // between the points checked.
  if (seen.IsVoid()) return Handle(Geom_Surface)();
  seen.Enlarge(0.2 * std::sqrt(seen.SquareExtent()) + 0.1);
  for (int i = 1; i <= fit->NbUPoles(); ++i) {
    for (int j = 1; j <= fit->NbVPoles(); ++j) {
      if (seen.IsOut(fit->Pole(i, j))) return Handle(Geom_Surface)();
    }
  }
  close_up(fit, off->IsUPeriodic(), off->IsVPeriodic());
  g_creased.push_back(fit);
  return fit;
}

static bool ruled_c1_joins(const Handle(Geom_BSplineSurface)& s) {
  if (s->IsUPeriodic() || s->IsVPeriodic() || s->UDegree() != 1 ||
      s->NbUPoles() != 2 || s->NbUKnots() != 2 || s->VDegree() < 2 ||
      s->VMultiplicity(1) != s->VDegree() + 1 ||
      s->VMultiplicity(s->NbVKnots()) != s->VDegree() + 1) return false;
  struct H { double x[4]; };
  auto pole = [&](int u, int v, const gp_Pnt& anchor) {
    H h{}; const gp_Pnt p = s->Pole(u, v); const double w = s->Weight(u, v);
    h.x[0] = (p.X()-anchor.X())*w; h.x[1] = (p.Y()-anchor.Y())*w;
    h.x[2] = (p.Z()-anchor.Z())*w; h.x[3] = w;
    return h;
  };
  int shared = 1;
  for (int k = 2; k < s->NbVKnots(); ++k) {
    const int mult = s->VMultiplicity(k); shared += mult;
    if (mult < s->VDegree()) continue;
    if (mult != s->VDegree() || shared <= 1 || shared >= s->NbVPoles()) return false;
    const double dl = s->VKnot(k)-s->VKnot(k-1), dr = s->VKnot(k+1)-s->VKnot(k);
    if (!(dl > 0 && dr > 0)) return false;
    // Subtract a common local anchor before weighting. The proof must not
    // become more permissive merely because a model is far from the origin.
    const gp_Pnt anchor = s->Pole(1, shared);
    H h[2], d[2], left[2], right[2];
    for (int u = 0; u < 2; ++u) {
      h[u] = pole(u+1, shared, anchor); H a = pole(u+1, shared-1, anchor), b = pole(u+1, shared+1, anchor);
      if (!(h[u].x[3] > 0 && a.x[3] > 0 && b.x[3] > 0)) return false;
      for (int c = 0; c < 4; ++c) {
        if (!std::isfinite(h[u].x[c]) || !std::isfinite(a.x[c]) || !std::isfinite(b.x[c])) return false;
        left[u].x[c] = (h[u].x[c]-a.x[c])/dl;
        right[u].x[c] = (b.x[c]-h[u].x[c])/dr;
        d[u].x[c] = left[u].x[c]-right[u].x[c];
        if (!std::isfinite(left[u].x[c]) || !std::isfinite(right[u].x[c]) || !std::isfinite(d[u].x[c])) return false;
      }
    }
    for (int c = 0; c < 3; ++c) {
      auto cross = [&](const H& a, const H& b) { return a.x[c]*b.x[3]-a.x[3]*b.x[c]; };
      const double q[3] = {cross(d[0],h[0]), (cross(d[0],h[1])+cross(d[1],h[0]))/2, cross(d[1],h[1])};
      double scale = 0;
      for (int a = 0; a < 2; ++a) for (int b = 0; b < 2; ++b) {
        const double lscale = std::abs(left[a].x[c]*h[b].x[3])+std::abs(left[a].x[3]*h[b].x[c]);
        const double rscale = std::abs(right[a].x[c]*h[b].x[3])+std::abs(right[a].x[3]*h[b].x[c]);
        if (!std::isfinite(lscale) || !std::isfinite(rscale)) return false;
        scale = std::max(scale, std::max(lscale, rscale));
      }
      if (!std::isfinite(scale)) return false;
      for (double value : q) if (!std::isfinite(value) || std::abs(value) > 1e-11*std::max(scale, 1e-12)) return false;
    }
  }
  return true;
}

struct Rd {
  const double* d;
  size_t n, at = 0;
  double f() {
    if (at >= n) throw Bad{"brep stream ended early"};
    return d[at++];
  }
  size_t idx(size_t cap) {
    double v = f();
    if (!std::isfinite(v) || v < 0 || v >= double(cap)) throw Bad{"brep index out of range"};
    return size_t(v);
  }
  long opt() {
    double v = f();
    return (std::isfinite(v) && v >= 0) ? long(v) : -1;
  }
  bool b() { return f() != 0.0; }
  gp_Pnt p() {
    double x = f(), y = f(), z = f();
    if (!std::isfinite(x) || !std::isfinite(y) || !std::isfinite(z)) throw Bad{"non-finite coordinate"};
    return gp_Pnt(x, y, z);
  }
  gp_Dir dir() {
    gp_Pnt v = p();
    gp_Vec w(v.XYZ());
    if (w.Magnitude() < 1e-300) throw Bad{"zero direction"};
    return gp_Dir(w);
  }
};

const size_t CAP = size_t(1) << 24;

gp_Ax3 frame(const gp_Pnt& o, const gp_Dir& z, const gp_Dir& x) {
  // Re-orthogonalize x against z (files are not always exact).
  gp_Vec xv(x.XYZ());
  gp_Vec zv(z.XYZ());
  xv = xv - zv * xv.Dot(zv);
  if (xv.Magnitude() < 1e-12) return gp_Ax3(o, z);
  return gp_Ax3(o, z, gp_Dir(xv));
}

void knots(Rd& r, std::vector<double>& k, std::vector<int>& m) {
  size_t n = r.idx(CAP);
  k.resize(n);
  m.resize(n);
  for (size_t i = 0; i < n; ++i) k[i] = r.f();
  for (size_t i = 0; i < n; ++i) m[i] = int(r.idx(1 << 16));
  // Parasolid keeps knots that differ only in the last bits (seen in real Shapr3D projects); OCCT refuses knots
  // closer than its epsilon. Space them apart by a hair: merging them could push a multiplicity past the degree.
  for (size_t i = 1; i < n; ++i) {
    double gap = 1e-12 * (1.0 + std::fabs(k[i - 1]));
    if (k[i] - k[i - 1] < gap) k[i] = k[i - 1] + gap;
  }
}

// Whether the poles fit a clamped (open) knot vector. Parasolid flags some closed splines periodic while storing
// them clamped, which OCCT's periodic form refuses ("poles and degree mismatch"); read those as open.
bool clamped_fit(int deg, size_t np, const std::vector<int>& m) {
  long sum = 0;
  for (int x : m) sum += x;
  return sum - deg - 1 == long(np);
}

// The parameter of the point of `g` nearest `at` and its distance: an orthogonal projection, or one of the ends of a
// bounded curve when that is nearer (a vertex a little past the end of a spline has no orthogonal foot).
bool nearest_on_curve(const Handle(Geom_Curve)& g, const gp_Pnt& at, double& param, double& dist) {
  bool found = false;
  GeomAPI_ProjectPointOnCurve pr(at, g);
  if (pr.NbPoints() > 0) {
    param = pr.LowerDistanceParameter();
    dist = pr.LowerDistance();
    found = true;
  }
  double ends[2] = {g->FirstParameter(), g->LastParameter()};
  for (double t : ends) {
    if (Precision::IsInfinite(t)) continue;
    double d = g->Value(t).Distance(at);
    if (!found || d < dist) {
      param = t;
      dist = d;
      found = true;
    }
  }
  return found;
}

// The same for a curve in a surface's (u, v): searched along the curve in space, so a periodic surface's seam or a
// vertex just past the curve's end doesn't matter. Samples, then narrows the best bracket.
bool nearest_on_pcurve(const Handle(Geom2d_Curve)& g2, const Handle(Geom_Surface)& s, const gp_Pnt& at, double& param, double& dist) {
  double a = g2->FirstParameter(), b = g2->LastParameter();
  if (Precision::IsInfinite(a) || Precision::IsInfinite(b) || !(b > a)) return false;
  auto d = [&](double t) {
    gp_Pnt2d q = g2->Value(t);
    return s->Value(q.X(), q.Y()).Distance(at);
  };
  const int n = 96;
  int best = 0;
  double bd = d(a);
  for (int k = 1; k <= n; ++k) {
    double v = d(a + (b - a) * k / n);
    if (v < bd) {
      bd = v;
      best = k;
    }
  }
  double lo = a + (b - a) * std::max(best - 1, 0) / n, hi = a + (b - a) * std::min(best + 1, n) / n;
  const double g = 0.5 * (std::sqrt(5.0) - 1.0);
  double x1 = hi - g * (hi - lo), x2 = lo + g * (hi - lo), f1 = d(x1), f2 = d(x2);
  for (int it = 0; it < 80 && hi - lo > 1e-14 * (1.0 + std::fabs(hi)); ++it) {
    if (f1 < f2) {
      hi = x2;
      x2 = x1;
      f2 = f1;
      x1 = hi - g * (hi - lo);
      f1 = d(x1);
    } else {
      lo = x1;
      x1 = x2;
      f1 = f2;
      x2 = lo + g * (hi - lo);
      f2 = d(x2);
    }
  }
  param = 0.5 * (lo + hi);
  dist = d(param);
  if (bd < dist) {
    param = a + (b - a) * best / n;
    dist = bd;
  }
  return std::isfinite(dist);
}

// Puts `g2` (a curve in the face's (u, v) through the edge's vertices, either way round) on the edge for this face,
// cut to the edge's vertices and reparametrized over the edge's range. Leaves the edge alone when the curve doesn't
// follow it; the kernel then projects the edge as before.
void attach_pcurve(BRep_Builder& bb, const TopoDS_Edge& edge, const TopoDS_Face& face, const Handle(Geom_Surface)& s,
                   const Handle(Geom2d_Curve)& g2) {
  try {
    Handle(Geom2d_BSplineCurve) bs = Handle(Geom2d_BSplineCurve)::DownCast(g2);
    if (bs.IsNull()) return;
    double f, l;
    Handle(Geom_Curve) c3 = BRep_Tool::Curve(edge, f, l);
    if (c3.IsNull() || !(l > f)) return;
    TopoDS_Vertex va, vb;
    TopExp::Vertices(edge, va, vb);
    if (va.IsNull() || vb.IsNull()) return;
    double tol = std::max(BRep_Tool::Tolerance(edge), 1e-7);
    double qa, qb, da, db;
    if (va.IsSame(vb)) {
      qa = bs->FirstParameter();
      qb = bs->LastParameter();
    } else {
      if (!nearest_on_pcurve(bs, s, BRep_Tool::Pnt(va), qa, da) || !nearest_on_pcurve(bs, s, BRep_Tool::Pnt(vb), qb, db)) return;
      double vtol = std::max(BRep_Tool::Tolerance(va), BRep_Tool::Tolerance(vb));
      if (da > 10 * vtol + 1e-3 || db > 10 * vtol + 1e-3) return;
    }
    if (std::fabs(qb - qa) < 1e-12) return;
    bool rev = qb < qa;
    Handle(Geom2d_BSplineCurve) cut = Handle(Geom2d_BSplineCurve)::DownCast(bs->Copy());
    double lo = std::min(qa, qb), hi = std::max(qa, qb);
    if (lo > cut->FirstParameter() + 1e-12 || hi < cut->LastParameter() - 1e-12) cut->Segment(lo, hi);
    if (rev) cut->Reverse();
    // Map the curve's range linearly onto the edge's.
    TColStd_Array1OfReal k(1, cut->NbKnots());
    cut->Knots(k);
    double k0 = k(k.Lower()), k1 = k(k.Upper());
    if (!(k1 > k0)) return;
    for (int j = k.Lower(); j <= k.Upper(); ++j) k(j) = f + (k(j) - k0) * (l - f) / (k1 - k0);
    // Keep strictly increasing knots after rounding.
    for (int j = k.Lower() + 1; j <= k.Upper(); ++j)
      if (k(j) <= k(j - 1)) return;
    cut->SetKnots(k);
    // It must follow the edge: compare a few points in space.
    double worst = 0;
    for (int j = 1; j < 8; ++j) {
      double t = f + (l - f) * j / 8.0;
      gp_Pnt2d q = cut->Value(t);
      worst = std::max(worst, s->Value(q.X(), q.Y()).Distance(c3->Value(t)));
    }
    double size = c3->Value(f).Distance(c3->Value(0.5 * (f + l))) + c3->Value(l).Distance(c3->Value(0.5 * (f + l)));
    if (worst > std::max(0.05 * size, 100 * tol) + 1e-3) return;
    bb.UpdateEdge(edge, cut, face, tol);
    if (worst > tol) bb.UpdateEdge(edge, worst * 1.01);
    // The parameters agree only roughly: let SameParameter settle them.
    bb.SameParameter(edge, false);
  } catch (const Standard_Failure&) {
  }
}

// Newton steps from `uv` toward the point of the surface nearest `p` (the foot of the perpendicular), kept inside
// the surface's bounds. Returns the distance reached.
double foot(const Handle(Geom_Surface)& s, const gp_Pnt& p, gp_Pnt2d& uv) {
  double u0, u1, v0, v1;
  s->Bounds(u0, u1, v0, v1);
  // A periodic direction isn't clamped, so the curve stays continuous across the seam.
  bool pu = s->IsUPeriodic(), pv = s->IsVPeriodic();
  auto clamp = [](double x, double lo, double hi, bool periodic) {
    if (periodic || Precision::IsInfinite(lo) || Precision::IsInfinite(hi)) return x;
    return std::min(std::max(x, lo), hi);
  };
  const double wide = Precision::IsInfinite(u0) || Precision::IsInfinite(u1) ? 1 : u1 - u0;
  const double tall = Precision::IsInfinite(v0) || Precision::IsInfinite(v1) ? 1 : v1 - v0;
  double u = uv.X(), v = uv.Y();
  for (int it = 0; it < 30; ++it) {
    gp_Pnt q;
    gp_Vec su, sv;
    s->D1(u, v, q, su, sv);
    gp_Vec d(q, p);
    double a = su.Dot(su), b = su.Dot(sv), c = sv.Dot(sv), r1 = su.Dot(d), r2 = sv.Dot(d);
    double det = a * c - b * b;
    if (!(std::fabs(det) > 1e-300)) break;
    double du = (r1 * c - r2 * b) / det, dv = (a * r2 - b * r1) / det;
    // At a pole (the tip of a dome) every v is the same point: v stays as it was, else it runs off to anywhere.
    if (std::sqrt(c) * tall < 1e-5 && a > 0) {
      dv = 0;
      du = r1 / a;
    } else if (std::sqrt(a) * wide < 1e-5 && c > 0) {
      du = 0;
      dv = r2 / c;
    }
    double nu = clamp(u + du, u0, u1, pu), nv = clamp(v + dv, v0, v1, pv);
    bool done = std::fabs(nu - u) < 1e-13 * (1 + std::fabs(u)) && std::fabs(nv - v) < 1e-13 * (1 + std::fabs(v));
    u = nu;
    v = nv;
    if (done) break;
  }
  uv.SetCoord(u, v);
  return s->Value(u, v).Distance(p);
}

// Curves in (u, v) for the edges of curved faces that have none yet: points along each edge put on the surface by
// Newton steps from the previous one, then interpolated at the edge's own parameters. ShapeFix would otherwise
// project them with a full search for most points, which takes seconds per face on big spline surfaces. An edge whose
// points don't land on the surface is left to ShapeFix.
void pcurves_by_marching(BRep_Builder& bb, const TopoDS_Shape& shape) {
  for (TopExp_Explorer fx(shape, TopAbs_FACE); fx.More(); fx.Next()) {
    TopoDS_Face face = TopoDS::Face(fx.Current());
    TopLoc_Location loc;
    Handle(Geom_Surface) s = BRep_Tool::Surface(face, loc);
    // Planes need no curves stored; ShapeFix projects onto them exactly.
    if (s.IsNull() || !loc.IsIdentity() || s->IsKind(STANDARD_TYPE(Geom_Plane))) continue;
    TopTools_IndexedMapOfShape seen, twice;
    for (TopExp_Explorer ex(face, TopAbs_EDGE); ex.More(); ex.Next())
      if (seen.Contains(ex.Current())) twice.Add(ex.Current());
      else seen.Add(ex.Current());
    // Edges in the order their loops run (and with the sense they run in), so on a periodic surface each edge's curve
    // can start where the one before it ended: a loop across the seam stays one piece in (u, v).
    std::vector<TopoDS_Edge> order;
    for (TopExp_Explorer wx(face, TopAbs_WIRE); wx.More(); wx.Next())
      for (BRepTools_WireExplorer we(TopoDS::Wire(wx.Current()), face); we.More(); we.Next()) order.push_back(we.Current());
    for (int k = 1; k <= seen.Extent(); ++k) {
      bool listed = false;
      for (auto& o : order) listed = listed || o.IsSame(seen(k));
      if (!listed) order.push_back(TopoDS::Edge(seen(k)));
    }
    double pu = s->IsUPeriodic() ? s->UPeriod() : 0, pv = s->IsVPeriodic() ? s->VPeriod() : 0;
    bool have_end = false;
    gp_Pnt2d last_end;
    for (auto& e : order) {
      if (twice.Contains(e) || BRep_Tool::Degenerated(e)) {
        have_end = false;
        continue;
      }
      try {
        double a, b;
        if (Handle(Geom2d_Curve) has = BRep_Tool::CurveOnSurface(e, face, a, b); !has.IsNull()) {
          // A curve the file gave is in the surface's first period: moved by whole periods to carry on from the edge
          // before it.
          bool backward = e.Orientation() == TopAbs_REVERSED;
          gp_Pnt2d start = has->Value(backward ? b : a), end = has->Value(backward ? a : b);
          if (have_end && (pu > 0 || pv > 0)) {
            double du = pu > 0 ? pu * std::round((last_end.X() - start.X()) / pu) : 0;
            double dv = pv > 0 ? pv * std::round((last_end.Y() - start.Y()) / pv) : 0;
            if (du != 0 || dv != 0) {
              Handle(Geom2d_Curve) moved = Handle(Geom2d_Curve)::DownCast(has->Copy());
              moved->Translate(gp_Vec2d(du, dv));
              bb.UpdateEdge(e, moved, face, BRep_Tool::Tolerance(e));
              end.SetCoord(end.X() + du, end.Y() + dv);
            }
          }
          last_end = end;
          have_end = true;
          continue;
        }
        double f, l;
        Handle(Geom_Curve) c = BRep_Tool::Curve(e, f, l);
        if (c.IsNull() || !(l > f)) continue;
        TopLoc_Location el;
        BRep_Tool::Curve(e, el, f, l);
        if (!el.IsIdentity()) continue;
        int n = 24;
        Handle(Geom_BSplineCurve) cb = Handle(Geom_BSplineCurve)::DownCast(c);
        if (!cb.IsNull()) n = std::min(4000, std::max(n, 3 * cb->NbKnots()));
        Handle(TColgp_HArray1OfPnt2d) uv = new TColgp_HArray1OfPnt2d(1, n + 1);
        Handle(TColStd_HArray1OfReal) ts = new TColStd_HArray1OfReal(1, n + 1);
        double tol = std::max(BRep_Tool::Tolerance(e), 1e-6), worst = 0;
        gp_Pnt2d at;
        {
          GeomAPI_ProjectPointOnSurf ps(c->Value(f + (l - f) * (n / 2) / n), s);
          if (ps.NbPoints() == 0) continue;
          double u, v;
          ps.LowerDistanceParameters(u, v);
          at.SetCoord(u, v);
        }
        // From the middle out to both ends: an end may sit at a pole of the surface, where (u, v) can't be found from
        // the point alone.
        bool ok = true;
        const gp_Pnt2d middle = at;
        for (int i = 0; i <= n && ok; ++i) {
          const int j = i <= n - n / 2 ? n / 2 + i : n - i;
          double t = f + (l - f) * j / n;
          if (i == n - n / 2 + 1) at = uv->Value(n / 2 + 1);
          const gp_Pnt2d before = i == 0 ? middle : at;
          double d = foot(s, c->Value(t), at);
          // Round a thin tube a step along the rim is many times the tube's radius, and Newton comes back whole turns
          // away: the turn nearest the point before is the one the curve is on.
          if (i > 0 && pu > 0) at.SetX(at.X() - pu * std::round((at.X() - before.X()) / pu));
          if (i > 0 && pv > 0) at.SetY(at.Y() - pv * std::round((at.Y() - before.Y()) / pv));
          worst = std::max(worst, d);
          if (d > 10 * tol + 1e-2) ok = false;
          uv->SetValue(j + 1, at);
          ts->SetValue(j + 1, t);
        }
        if (!ok) continue;
        // Points must be distinct in (u, v) for the interpolation.
        for (int j = 2; j <= n + 1 && ok; ++j)
          if (uv->Value(j).Distance(uv->Value(j - 1)) < 1e-12) ok = false;
        if (!ok) continue;
        // Whole periods added so the edge starts (in the loop's sense) where the edge before it ended.
        bool backward = e.Orientation() == TopAbs_REVERSED;
        gp_Pnt2d start = uv->Value(backward ? n + 1 : 1), end = uv->Value(backward ? 1 : n + 1);
        if (have_end && (pu > 0 || pv > 0)) {
          double du = pu > 0 ? pu * std::round((last_end.X() - start.X()) / pu) : 0;
          double dv = pv > 0 ? pv * std::round((last_end.Y() - start.Y()) / pv) : 0;
          if (du != 0 || dv != 0) {
            for (int j = 1; j <= n + 1; ++j) uv->SetValue(j, gp_Pnt2d(uv->Value(j).X() + du, uv->Value(j).Y() + dv));
            end.SetCoord(end.X() + du, end.Y() + dv);
          }
        }
        last_end = end;
        have_end = true;
        Geom2dAPI_Interpolate in(uv, ts, false, 1e-12);
        in.Perform();
        if (!in.IsDone()) continue;
        Handle(Geom2d_BSplineCurve) pc = in.Curve();
        // Check between the samples.
        for (int j = 0; j < n; ++j) {
          double t = f + (l - f) * (j + 0.5) / n;
          gp_Pnt2d q = pc->Value(t);
          worst = std::max(worst, s->Value(q.X(), q.Y()).Distance(c->Value(t)));
        }
        if (worst > 10 * tol + 1e-2) continue;
        bb.UpdateEdge(e, pc, face, std::max(BRep_Tool::Tolerance(e), worst * 1.5));
      } catch (const Standard_Failure&) {
      }
    }
  }
}

Handle(Geom_Curve) read_curve3(Rd& r, size_t kind) {
  switch (kind) {
    case 0: {
      gp_Pnt o = r.p();
      gp_Dir d = r.dir();
      return new Geom_Line(gp_Ax1(o, d));
    }
    case 1: {
      gp_Pnt c = r.p();
      gp_Dir n = r.dir(), x = r.dir();
      double rad = r.f();
      if (!(rad > 0)) throw Bad{"circle radius"};
      return new Geom_Circle(frame(c, n, x).Ax2(), rad);
    }
    case 2: {
      gp_Pnt c = r.p();
      gp_Dir n = r.dir(), x = r.dir();
      double a = r.f(), b = r.f();
      if (!(a > 0 && b > 0)) throw Bad{"ellipse radii"};
      if (a >= b) return new Geom_Ellipse(frame(c, n, x).Ax2(), a, b);
      // OCCT wants major >= minor: turn the frame a quarter.
      gp_Ax3 f = frame(c, n, x);
      return new Geom_Ellipse(gp_Ax2(c, n, f.YDirection()), b, a);
    }
    case 3: {
      int deg = int(r.idx(64));
      size_t np = r.idx(CAP);
      bool periodic = r.b(), rational = r.b();
      TColgp_Array1OfPnt poles(1, int(np));
      for (size_t i = 0; i < np; ++i) poles(int(i) + 1) = r.p();
      TColStd_Array1OfReal w(1, int(np));
      if (rational)
        for (size_t i = 0; i < np; ++i) w(int(i) + 1) = r.f();
      std::vector<double> k;
      std::vector<int> m;
      knots(r, k, m);
      if (k.empty()) throw Bad{"no knots"};
      TColStd_Array1OfReal kk(1, int(k.size()));
      TColStd_Array1OfInteger mm(1, int(m.size()));
      for (size_t i = 0; i < k.size(); ++i) {
        kk(int(i) + 1) = k[i];
        mm(int(i) + 1) = m[i];
      }
      if (periodic && clamped_fit(deg, np, m)) periodic = false;
      Handle(Geom_BSplineCurve) bc =
          rational ? new Geom_BSplineCurve(poles, w, kk, mm, deg, periodic) : new Geom_BSplineCurve(poles, kk, mm, deg, periodic);
      // Stored unclamped (end knots below degree + 1, the way Parasolid keeps a closed curve): clamped to its own range
      // it is the same curve, and OCCT's edge and face building then follow it all the way round.
      if (!periodic && (m.front() <= deg || m.back() <= deg)) {
        try {
          bc->Segment(bc->FirstParameter(), bc->LastParameter());
          // Cut to its range, a ring's two ends are a rounding error apart; closed counts only when they're the same.
          if (const gp_Pnt start = bc->Pole(1); start.Distance(bc->Pole(bc->NbPoles())) < 1e-7) bc->SetPole(bc->NbPoles(), start);
        } catch (Standard_Failure&) {
        }
      }
      return bc;
    }
    case 4: {
      size_t np = r.idx(CAP);
      if (np < 2) throw Bad{"interpolated curve needs two points"};
      Handle(TColgp_HArray1OfPnt) pts = new TColgp_HArray1OfPnt(1, int(np));
      for (size_t i = 0; i < np; ++i) pts->SetValue(int(i) + 1, r.p());
      // A curve that comes back to its start without a corner there goes round smoothly (and an edge may then run
      // across its start).
      const bool ring = np > 4 && pts->Value(1).Distance(pts->Value(int(np))) < 1e-6 &&
                        gp_Vec(pts->Value(1), pts->Value(2)).Angle(gp_Vec(pts->Value(int(np) - 1), pts->Value(int(np)))) < 0.8;
      if (ring) {
        Handle(TColgp_HArray1OfPnt) once = new TColgp_HArray1OfPnt(1, int(np) - 1);
        for (int i = 1; i < int(np); ++i) once->SetValue(i, pts->Value(i));
        GeomAPI_Interpolate round(once, true, 1e-7);
        round.Perform();
        if (round.IsDone()) return Handle(Geom_Curve)(round.Curve());
      }
      GeomAPI_Interpolate in(pts, false, 1e-7);
      in.Perform();
      if (!in.IsDone()) throw Bad{"could not interpolate an intersection curve"};
      // Spelled out: GCC won't turn the B-spline handle into the base handle on return.
      return Handle(Geom_Curve)(in.Curve());
    }
  }
  throw Bad{"unknown curve kind"};
}

Handle(Geom2d_Curve) read_curve2(Rd& r) {
  int deg = int(r.idx(64));
  size_t np = r.idx(CAP);
  bool periodic = r.b(), rational = r.b();
  TColgp_Array1OfPnt2d poles(1, int(np));
  for (size_t i = 0; i < np; ++i) {
    double u = r.f(), v = r.f();
    poles(int(i) + 1) = gp_Pnt2d(u, v);
  }
  TColStd_Array1OfReal w(1, int(np));
  if (rational)
    for (size_t i = 0; i < np; ++i) w(int(i) + 1) = r.f();
  std::vector<double> k;
  std::vector<int> m;
  knots(r, k, m);
  if (k.empty()) throw Bad{"no knots"};
  TColStd_Array1OfReal kk(1, int(k.size()));
  TColStd_Array1OfInteger mm(1, int(m.size()));
  for (size_t i = 0; i < k.size(); ++i) {
    kk(int(i) + 1) = k[i];
    mm(int(i) + 1) = m[i];
  }
  if (periodic && clamped_fit(deg, np, m)) periodic = false;
  if (rational) return new Geom2d_BSplineCurve(poles, w, kk, mm, deg, periodic);
  return new Geom2d_BSplineCurve(poles, kk, mm, deg, periodic);
}

struct Curve {
  Handle(Geom_Curve) c3;
  Handle(Geom2d_Curve) c2;
  long surface = -1;
};

// A curve in (u, v) that goes right round a periodic surface, carried on for a second turn (its parameters run on at
// the same pace); null for any other curve.
Handle(Geom2d_BSplineCurve) two_turns(const Handle(Geom2d_Curve)& given, const Handle(Geom_Surface)& s) {
  Handle(Geom2d_BSplineCurve) c = Handle(Geom2d_BSplineCurve)::DownCast(given);
  if (c.IsNull() || c->IsPeriodic()) return {};
  const gp_Vec2d turn(c->StartPoint(), c->EndPoint());
  auto whole = [](double x, bool periodic, double period) {
    if (!periodic) return std::fabs(x) < 1e-9;
    return std::fabs(x / period - std::round(x / period)) < 1e-6;
  };
  if (turn.Magnitude() < 1e-9 || !whole(turn.X(), s->IsUPeriodic(), s->IsUPeriodic() ? s->UPeriod() : 0) ||
      !whole(turn.Y(), s->IsVPeriodic(), s->IsVPeriodic() ? s->VPeriod() : 0))
    return {};
  const int n = c->NbPoles(), nk = c->NbKnots(), deg = c->Degree();
  if (c->Multiplicity(1) != deg + 1 || c->Multiplicity(nk) != deg + 1) return {};
  TColgp_Array1OfPnt2d poles(1, 2 * n - 1);
  TColStd_Array1OfReal w(1, 2 * n - 1), k(1, 2 * nk - 1);
  TColStd_Array1OfInteger m(1, 2 * nk - 1);
  const double span = c->LastParameter() - c->FirstParameter(), weight = c->Weight(n) / c->Weight(1);
  for (int i = 1; i <= n; ++i) {
    poles(i) = c->Pole(i);
    w(i) = c->Weight(i);
    if (i == 1) continue;
    poles(n + i - 1) = c->Pole(i).Translated(turn);
    w(n + i - 1) = c->Weight(i) * weight;
  }
  for (int i = 1; i <= nk; ++i) {
    k(i) = c->Knot(i);
    m(i) = c->Multiplicity(i);
    if (i == 1) continue;
    k(nk + i - 1) = c->Knot(i) + span;
    m(nk + i - 1) = c->Multiplicity(i);
  }
  m(nk) = deg;
  Handle(Geom2d_BSplineCurve) out = new Geom2d_BSplineCurve(poles, w, k, m, deg);
  out->RemoveKnot(nk, 0, 1e-9);  // a straight run stays one piece
  return out;
}

// ---- Seams ---------------------------------------------------------------------------------------
// A band (a face that goes all the way round its surface between two rims) needs a seam: an edge from one rim to the
// other that the face uses on both sides. The files don't have it. ShapeFix can add one, but it cuts the rims, which
// the faces beyond share, and the second of two such neighbours then came out torn or empty. Here the seam is put in
// exactly: both rims are cut where one line of the surface crosses them, and the face becomes one loop.

struct BandEdge {
  TopoDS_Edge edge;            // with its sense in the loop, the face being forward
  Handle(Geom2d_Curve) curve;  // in the face's (u, v)
  double from, to;             // its parameters where the loop enters and leaves it
  double du = 0, dv = 0;       // whole periods it is moved by
  gp_Pnt2d at(double t) const {
    gp_Pnt2d q = curve->Value(t);
    return gp_Pnt2d(q.X() + du, q.Y() + dv);
  }
  double& shift(int dir) { return dir == 0 ? du : dv; }
};
using BandLoop = std::vector<BandEdge>;

double coord(const gp_Pnt2d& p, int dir) { return dir == 0 ? p.X() : p.Y(); }

// Parameter of `e` where its curve reaches `target` in `dir` (it starts and ends on either side of it).
double reach(const BandEdge& e, int dir, double target) {
  double a = e.from, b = e.to;
  const bool below = coord(e.at(a), dir) < target;
  for (int i = 0; i < 80; ++i) {
    const double m = 0.5 * (a + b);
    if ((coord(e.at(m), dir) < target) == below) a = m;
    else b = m;
  }
  return 0.5 * (a + b);
}

// `e` cut at `t`, for every face that uses it: two edges on the same curves with a new vertex between them.
bool cut_edge(BRep_Builder& bb, const TopoDS_Edge& given, double t, const Handle(ShapeBuild_ReShape)& context, TopoDS_Edge& first,
              TopoDS_Edge& second) {
  TopoDS_Edge e = TopoDS::Edge(given.Oriented(TopAbs_FORWARD));
  double f, l;
  Handle(Geom_Curve) c = BRep_Tool::Curve(e, f, l);
  TopoDS_Vertex va, vb, vm;
  TopExp::Vertices(e, va, vb);
  if (c.IsNull() || va.IsNull() || vb.IsNull() || !BRep_Tool::SameRange(e) || !(t > f && t < l)) return false;
  bb.MakeVertex(vm, c->Value(t), BRep_Tool::Tolerance(e));
  first = TopoDS::Edge(e.EmptyCopied());
  bb.Add(first, va.Oriented(TopAbs_FORWARD));
  bb.Add(first, vm.Oriented(TopAbs_REVERSED));
  bb.Range(first, f, t);
  second = TopoDS::Edge(e.EmptyCopied());
  bb.Add(second, vm.Oriented(TopAbs_FORWARD));
  bb.Add(second, vb.Oriented(TopAbs_REVERSED));
  bb.Range(second, t, l);
  TopoDS_Wire both;
  bb.MakeWire(both);
  bb.Add(both, first);
  bb.Add(both, second);
  context->Replace(e, both);
  return true;
}

// Gives the band `given` its seam; false (and nothing changed) when it isn't a plain band or its loops aren't all
// placed in (u, v).
bool seam_band(BRep_Builder& bb, const TopoDS_Face& given, bool own_surface, const Handle(ShapeBuild_ReShape)& context) {
  TopLoc_Location loc;
  TopoDS_Face face = TopoDS::Face(given.Oriented(TopAbs_FORWARD));
  Handle(Geom_Surface) s = BRep_Tool::Surface(face, loc);
  if (s.IsNull() || !loc.IsIdentity() || !(s->IsUPeriodic() || s->IsVPeriodic())) return false;
  const double period[2] = {s->IsUPeriodic() ? s->UPeriod() : 0, s->IsVPeriodic() ? s->VPeriod() : 0};
  auto apart = [&](const gp_Pnt2d& a, const gp_Pnt2d& b) {
    for (int d = 0; d < 2; ++d)
      if (period[d] > 0 && std::fabs(coord(a, d) - coord(b, d)) > 0.1 * period[d]) return true;
    return s->Value(a.X(), a.Y()).Distance(s->Value(b.X(), b.Y())) > 0.05;
  };
  std::vector<BandLoop> loops;
  TopTools_MapOfShape seen;
  for (TopExp_Explorer wx(face, TopAbs_WIRE); wx.More(); wx.Next()) {
    TopoDS_Wire w = TopoDS::Wire(wx.Current());
    int count = 0;
    for (TopoDS_Iterator it(w); it.More(); it.Next()) ++count;
    BandLoop loop;
    for (BRepTools_WireExplorer we(w, face); we.More(); we.Next()) {
      BandEdge e;
      e.edge = we.Current();
      if (!seen.Add(e.edge) || BRep_Tool::Degenerated(e.edge)) return false;
      double a, b;
      e.curve = BRep_Tool::CurveOnSurface(e.edge, face, a, b);
      if (e.curve.IsNull()) return false;
      const bool backward = e.edge.Orientation() == TopAbs_REVERSED;
      e.from = backward ? b : a;
      e.to = backward ? a : b;
      // The loop in one run: each edge moved by whole periods to start where the one before it ended.
      if (!loop.empty()) {
        const gp_Pnt2d last = loop.back().at(loop.back().to), start = e.at(e.from);
        for (int d = 0; d < 2; ++d)
          if (period[d] > 0) e.shift(d) = period[d] * std::round((coord(last, d) - coord(start, d)) / period[d]);
        if (apart(last, e.at(e.from))) return false;
      }
      loop.push_back(e);
    }
    if (loop.empty() || int(loop.size()) != count) return false;
    loops.push_back(loop);
  }
  // The two rims: `up` runs to larger parameters in `dir`, `down` to smaller ones.
  int dir = -1, up = -1, down = -1;
  for (size_t i = 0; i < loops.size(); ++i) {
    const gp_Pnt2d a = loops[i].front().at(loops[i].front().from), b = loops[i].back().at(loops[i].back().to);
    bool rim = false;
    for (int d = 0; d < 2; ++d) {
      if (period[d] == 0) continue;
      const double turns = (coord(b, d) - coord(a, d)) / period[d];
      if (std::fabs(turns) < 0.01) continue;
      if (std::fabs(std::fabs(turns) - 1.0) > 0.01 || rim || (dir >= 0 && dir != d)) return false;
      rim = true;
      dir = d;
      int& which = turns > 0 ? up : down;
      if (which >= 0) return false;
      which = int(i);
    }
    if (!rim && apart(a, b)) return false;
  }
  if (up < 0 || down < 0) return false;
  const double P = period[dir], other = period[1 - dir];
  auto turn = [&](double x, double w) { return x - P * std::floor((x - w) / P); };  // into [w, w + P)
  // Where each loop runs, sampled: for the seam to miss the holes and to cross each rim once.
  auto samples = [&](const BandLoop& loop) {
    std::vector<gp_Pnt2d> out;
    for (const BandEdge& e : loop)
      for (int j = 0; j < 32; ++j) out.push_back(e.at(e.from + (e.to - e.from) * j / 32.0));
    out.push_back(loop.back().at(loop.back().to));
    return out;
  };
  std::vector<std::vector<gp_Pnt2d>> run;
  for (const BandLoop& l : loops) run.push_back(samples(l));
  auto crossings = [&](const std::vector<gp_Pnt2d>& pts, double w) {
    int n = 0;
    for (size_t j = 1; j < pts.size(); ++j)
      n += std::abs(int(std::floor((coord(pts[j], dir) - w) / P) - std::floor((coord(pts[j - 1], dir) - w) / P)));
    return n;
  };
  // The seam goes through a vertex of one rim, best one of each.
  struct At {
    double w;
    int cuts;
  };
  std::vector<At> tries;
  const double same = 1e-7 * P;
  for (int r : {up, down}) {
    for (const BandEdge& e : loops[size_t(r)]) {
      const double w = coord(e.at(e.from), dir);
      int cuts = 1;
      for (const BandEdge& o : loops[size_t(r == up ? down : up)]) {
        const double d = turn(coord(o.at(o.from), dir), w) - w;
        if (d < same || P - d < same) cuts = 0;
      }
      tries.push_back({w, cuts});
    }
  }
  std::stable_sort(tries.begin(), tries.end(), [](const At& a, const At& b) { return a.cuts < b.cuts; });
  double w = 0;
  bool found = false;
  for (const At& t : tries) {
    bool ok = true;
    for (size_t i = 0; i < loops.size() && ok; ++i) {
      if (int(i) == up || int(i) == down) {
        // Through a vertex the count at the vertex itself is either side's: look just beside it on both.
        ok = crossings(run[i], t.w + 1e-4 * P) == 1 && crossings(run[i], t.w - 1e-4 * P) == 1;
      } else {
        ok = crossings(run[i], t.w) == 0 && crossings(run[i], t.w + 1e-4 * P) == 0 && crossings(run[i], t.w - 1e-4 * P) == 0;
      }
    }
    if (ok) {
      w = t.w;
      found = true;
      break;
    }
  }
  if (!found) return false;
  // Each rim from the seam round to the seam again. Nothing is changed until both cuts are known to work.
  struct Cut {
    size_t index;  // the edge the seam meets
    double t;
    bool inside;  // it has to be cut there; else the seam meets its start
  };
  auto place = [&](BandLoop& loop, Cut& cut) {
    for (size_t i = 0; i < loop.size(); ++i) {
      const double d = turn(coord(loop[i].at(loop[i].from), dir), w) - w;
      if (d < same || P - d < same) {
        cut = {i, loop[i].from, false};
        return true;
      }
    }
    for (size_t i = 0; i < loop.size(); ++i) {
      const double a = coord(loop[i].at(loop[i].from), dir), b = coord(loop[i].at(loop[i].to), dir);
      const double k = std::floor((std::max(a, b) - w) / P), target = w + k * P;
      if (!(std::min(a, b) < target && target < std::max(a, b))) continue;
      cut = {i, reach(loop[i], dir, target), true};
      const double lo = std::min(loop[i].from, loop[i].to), hi = std::max(loop[i].from, loop[i].to), eps = 1e-7 * (hi - lo);
      return cut.t > lo + eps && cut.t < hi - eps && BRep_Tool::SameRange(loop[i].edge);
    }
    return false;
  };
  Cut cuts[2];
  if (!place(loops[size_t(up)], cuts[0]) || !place(loops[size_t(down)], cuts[1])) return false;
  TopoDS_Vertex ends[2];
  for (int r = 0; r < 2; ++r) {
    BandLoop& loop = loops[size_t(r == 0 ? up : down)];
    const Cut& cut = cuts[r];
    BandLoop from_seam;
    if (cut.inside) {
      const BandEdge whole = loop[cut.index];
      TopoDS_Edge first, second;
      if (!cut_edge(bb, whole.edge, cut.t, context, first, second)) return false;
      const bool backward = whole.edge.Orientation() == TopAbs_REVERSED;
      BandEdge before = whole, after = whole;
      before.edge = TopoDS::Edge((backward ? second : first).Oriented(whole.edge.Orientation()));
      after.edge = TopoDS::Edge((backward ? first : second).Oriented(whole.edge.Orientation()));
      before.to = cut.t;
      after.from = cut.t;
      from_seam.push_back(after);
      for (size_t i = 1; i < loop.size(); ++i) from_seam.push_back(loop[(cut.index + i) % loop.size()]);
      from_seam.push_back(before);
    } else {
      for (size_t i = 0; i < loop.size(); ++i) from_seam.push_back(loop[(cut.index + i) % loop.size()]);
    }
    ends[r] = TopExp::FirstVertex(from_seam.front().edge, true);
    // One run in (u, v): up from w to w + P, down from w + P to w.
    double at = r == 0 ? w : w + P;
    for (BandEdge& e : from_seam) {
      const double start = coord(e.at(e.from), dir);
      e.shift(dir) += P * std::round((at - start) / P);
      at = coord(e.at(e.to), dir);
    }
    loop = from_seam;
  }
  // On a surface that closes up the other way too, the rims bound two bands. A loop has its face on the left: above
  // the rim running to larger u, and on the smaller u side of one running to larger v.
  BandLoop &loop_up = loops[size_t(up)], &loop_down = loops[size_t(down)];
  const double c_up = coord(loop_up.front().at(loop_up.front().from), 1 - dir);
  double c_down = coord(loop_down.front().at(loop_down.front().from), 1 - dir);
  if (other > 0) {
    const double way = dir == 0 ? c_down - c_up : c_up - c_down;
    double k = -std::floor(way / other);
    if (way + k * other < 1e-9 * other) k += 1;
    const double move = (dir == 0 ? k : -k) * other;
    for (BandEdge& e : loop_down) e.shift(1 - dir) += move;
    c_down += move;
  }
  const double lo = dir == 0 ? c_up : c_down, hi = dir == 0 ? c_down : c_up;
  if (!(hi > lo)) return false;
  for (size_t i = 0; i < loops.size(); ++i) {
    if (int(i) == up || int(i) == down) continue;
    const gp_Pnt2d p = run[i].front();
    const double k = -std::floor((coord(p, dir) - w) / P) * P;
    const double across = other > 0 ? -std::floor((coord(p, 1 - dir) - lo) / other) * other : 0;
    for (BandEdge& e : loops[i]) {
      e.shift(dir) += k;
      e.shift(1 - dir) += across;
    }
  }
  // The seam runs to larger parameters along its line.
  Handle(Geom_Curve) line = dir == 0 ? s->UIso(w) : s->VIso(w);
  const TopoDS_Vertex &v_lo = ends[dir == 0 ? 0 : 1], &v_hi = ends[dir == 0 ? 1 : 0];
  TopoDS_Edge seam;
  bb.MakeEdge(seam, line, 1e-7);
  for (int r = 0; r < 2; ++r) {
    const TopoDS_Vertex& v = r == 0 ? v_lo : v_hi;
    const double gap = BRep_Tool::Pnt(v).Distance(line->Value(r == 0 ? lo : hi));
    if (gap > BRep_Tool::Tolerance(v)) bb.UpdateVertex(v, gap * 1.01 + 1e-7);
    bb.Add(seam, v.Oriented(r == 0 ? TopAbs_FORWARD : TopAbs_REVERSED));
  }
  bb.Range(seam, lo, hi);
  // Another face on this very surface keeps its own places in (u, v).
  const Handle(Geom_Surface) mine = own_surface ? s : Handle(Geom_Surface)::DownCast(s->Copy());
  TopoDS_Face made;
  bb.MakeFace(made, mine, BRep_Tool::Tolerance(face));
  auto side = [&](double at) -> Handle(Geom2d_Curve) {
    return dir == 0 ? new Geom2d_Line(gp_Pnt2d(at, 0), gp_Dir2d(0, 1)) : new Geom2d_Line(gp_Pnt2d(0, at), gp_Dir2d(1, 0));
  };
  // Forward it closes the loop on the far side in u, and on the near side in v.
  if (dir == 0) bb.UpdateEdge(seam, side(w + P), side(w), made, 1e-7);
  else bb.UpdateEdge(seam, side(w), side(w + P), made, 1e-7);
  bb.Range(seam, made, lo, hi);
  bb.Continuity(seam, made, made, GeomAbs_CN);
  auto put = [&](TopoDS_Wire& wire, const BandLoop& loop) {
    for (const BandEdge& e : loop) {
      if (!own_surface || e.du != 0 || e.dv != 0) {
        Handle(Geom2d_Curve) moved = Handle(Geom2d_Curve)::DownCast(e.curve->Copy());
        moved->Translate(gp_Vec2d(e.du, e.dv));
        bb.UpdateEdge(e.edge, moved, made, BRep_Tool::Tolerance(e.edge));
        bb.Range(e.edge, made, std::min(e.from, e.to), std::max(e.from, e.to));
      }
      bb.Add(wire, e.edge);
    }
  };
  TopoDS_Wire outer;
  bb.MakeWire(outer);
  put(outer, loop_up);
  bb.Add(outer, seam.Oriented(dir == 0 ? TopAbs_FORWARD : TopAbs_REVERSED));
  put(outer, loop_down);
  bb.Add(outer, seam.Oriented(dir == 0 ? TopAbs_REVERSED : TopAbs_FORWARD));
  outer.Closed(true);
  bb.Add(made, outer);
  for (size_t i = 0; i < loops.size(); ++i) {
    if (int(i) == up || int(i) == down) continue;
    TopoDS_Wire hole;
    bb.MakeWire(hole);
    put(hole, loops[i]);
    hole.Closed(true);
    bb.Add(made, hole);
  }
  context->Replace(given, made.Oriented(given.Orientation()));
  return true;
}

// Moves an edge's curve in a face's (u, v).
void shift_curve(BRep_Builder& bb, const TopoDS_Edge& edge, const TopoDS_Face& face, double du, double dv) {
  const TopoDS_Edge e = TopoDS::Edge(edge.Oriented(TopAbs_FORWARD));
  auto moved = [&](const TopoDS_Edge& side) {
    double a, b;
    Handle(Geom2d_Curve) c = BRep_Tool::CurveOnSurface(side, face, a, b);
    if (c.IsNull()) return c;
    c = Handle(Geom2d_Curve)::DownCast(c->Copy());
    c->Translate(gp_Vec2d(du, dv));
    return c;
  };
  Handle(Geom2d_Curve) one = moved(e);
  if (one.IsNull()) return;
  const double tol = BRep_Tool::Tolerance(e);
  if (BRep_Tool::IsClosed(e, face)) {
    bb.UpdateEdge(e, one, moved(TopoDS::Edge(e.Reversed())), face, tol);
  } else {
    bb.UpdateEdge(e, one, face, tol);
  }
}

// How many of the shape's faces lie on each surface. An edge's curve in (u, v) belongs to the surface, so one on a
// surface other faces share has to stay where it is.
std::map<const Geom_Surface*, int> surface_uses(const TopTools_IndexedMapOfShape& faces) {
  std::map<const Geom_Surface*, int> uses;
  for (int i = 1; i <= faces.Extent(); ++i) {
    TopLoc_Location loc;
    ++uses[BRep_Tool::Surface(TopoDS::Face(faces(i)), loc).get()];
  }
  return uses;
}

// The repair moves each loop of a face on a periodic surface into the first turn by itself. An outline that runs over
// the start of a turn and a hole in it then end up a turn apart, and the hole is taken for an outline and turned round:
// the hole is put back inside, going round the other way than its outline.
void gather_loops(BRep_Builder& bb, const TopoDS_Shape& shape) {
  struct Loop {
    TopoDS_Wire wire;
    double area = 0, u0 = 1e300, u1 = -1e300, v0 = 1e300, v1 = -1e300;
  };
  TopTools_IndexedMapOfShape faces;
  TopExp::MapShapes(shape, TopAbs_FACE, faces);
  auto uses = surface_uses(faces);
  for (int i = 1; i <= faces.Extent(); ++i) {
    TopoDS_Face face = TopoDS::Face(faces(i).Oriented(TopAbs_FORWARD));
    TopLoc_Location loc;
    Handle(Geom_Surface) s = BRep_Tool::Surface(face, loc);
    const double pu = s->IsUPeriodic() ? s->UPeriod() : 0, pv = s->IsVPeriodic() ? s->VPeriod() : 0;
    if ((pu == 0 && pv == 0) || uses[s.get()] > 1) continue;
    std::vector<Loop> loops;
    bool whole = true;
    for (TopoDS_Iterator it(face); it.More() && whole; it.Next()) {
      if (it.Value().ShapeType() != TopAbs_WIRE) continue;
      Loop l;
      l.wire = TopoDS::Wire(it.Value());
      gp_Pnt2d first, was;
      bool any = false;
      for (BRepTools_WireExplorer we(l.wire, face); we.More() && whole; we.Next()) {
        double a, b;
        Handle(Geom2d_Curve) c = BRep_Tool::CurveOnSurface(we.Current(), face, a, b);
        if (c.IsNull()) {
          whole = false;
          break;
        }
        if (we.Current().Orientation() == TopAbs_REVERSED) std::swap(a, b);
        for (int k = 0; k <= 32; ++k) {
          const gp_Pnt2d p = c->Value(a + (b - a) * k / 32);
          if (any) {
            // The loop has to run on from edge to edge, and not round the surface.
            if (k == 0 && was.Distance(p) > 1e-3) whole = false;
            l.area += 0.5 * (was.X() * p.Y() - was.Y() * p.X());
          } else {
            first = p;
          }
          any = true;
          was = p;
          l.u0 = std::min(l.u0, p.X()), l.u1 = std::max(l.u1, p.X());
          l.v0 = std::min(l.v0, p.Y()), l.v1 = std::max(l.v1, p.Y());
        }
      }
      whole = whole && any && first.Distance(was) < 1e-3;
      loops.push_back(l);
    }
    if (!whole || loops.size() < 2) continue;
    const Loop outer = *std::max_element(loops.begin(), loops.end(), [](const Loop& a, const Loop& b) { return std::fabs(a.area) < std::fabs(b.area); });
    if (!(outer.area > 0)) continue;
    for (const Loop& l : loops) {
      if (l.wire.IsSame(outer.wire)) continue;
      auto within = [&](double& by, double period, double lo, double hi, double olo, double ohi) {
        const double closest = period > 0 ? std::round((olo + ohi - lo - hi) * 0.5 / period) : 0;
        for (double k : {closest, closest - 1, closest + 1}) {
          by = k * period;
          if (lo + by > olo - 1e-6 && hi + by < ohi + 1e-6) return true;
          if (period == 0) break;
        }
        return false;
      };
      double du = 0, dv = 0;
      if (!within(du, pu, l.u0, l.u1, outer.u0, outer.u1) || !within(dv, pv, l.v0, l.v1, outer.v0, outer.v1)) continue;
      if (du != 0 || dv != 0)
        for (TopExp_Explorer ex(l.wire, TopAbs_EDGE); ex.More(); ex.Next()) shift_curve(bb, TopoDS::Edge(ex.Current()), face, du, dv);
      if (l.area > 0) {
        const bool was_free = face.Free();
        face.Free(true);
        bb.Remove(face, l.wire);
        bb.Add(face, l.wire.Reversed());
        face.Free(was_free);
      }
    }
  }
}

// Faces trimmed whole turns away from where their spline surface starts, brought back to its first turn. They are the
// same faces, but the kernel meshes and measures a spline by its knots, and those it only looks for in the first turn:
// the inner wall of a coiled pipe, one turn on, was meshed along its rims and hardly between them.
void bring_home(BRep_Builder& bb, const TopoDS_Shape& shape) {
  TopTools_IndexedMapOfShape faces;
  TopExp::MapShapes(shape, TopAbs_FACE, faces);
  auto uses = surface_uses(faces);
  for (int i = 1; i <= faces.Extent(); ++i) {
    const TopoDS_Face face = TopoDS::Face(faces(i).Oriented(TopAbs_FORWARD));
    TopLoc_Location loc;
    Handle(Geom_Surface) s = BRep_Tool::Surface(face, loc), base = s;
    while (base->IsKind(STANDARD_TYPE(Geom_OffsetSurface))) base = Handle(Geom_OffsetSurface)::DownCast(base)->BasisSurface();
    if (!base->IsKind(STANDARD_TYPE(Geom_BSplineSurface)) || uses[s.get()] > 1) continue;
    double u0, u1, v0, v1, fu0, fu1, fv0, fv1;
    s->Bounds(u0, u1, v0, v1);
    BRepTools::UVBounds(face, fu0, fu1, fv0, fv1);
    const double du = s->IsUPeriodic() ? -s->UPeriod() * std::floor((0.5 * (fu0 + fu1) - u0) / s->UPeriod()) : 0;
    const double dv = s->IsVPeriodic() ? -s->VPeriod() * std::floor((0.5 * (fv0 + fv1) - v0) / s->VPeriod()) : 0;
    if (du == 0 && dv == 0) continue;
    TopTools_IndexedMapOfShape edges;
    TopExp::MapShapes(face, TopAbs_EDGE, edges);
    for (int k = 1; k <= edges.Extent(); ++k) shift_curve(bb, TopoDS::Edge(edges(k)), face, du, dv);
  }
}

// How far a loop turns about an axis: a whole turn either way when it goes round it.
double turns_round(const TopoDS_Wire& wire, const gp_Ax1& axis) {
  const gp_Ax2 at(axis.Location(), axis.Direction());
  auto flat = [&](const gp_Pnt& p) {
    gp_Vec d(at.Location(), p);
    return gp_Vec2d(d.Dot(gp_Vec(at.XDirection())), d.Dot(gp_Vec(at.YDirection())));
  };
  double turn = 0;
  for (TopoDS_Iterator it(wire); it.More(); it.Next()) {
    const TopoDS_Edge& e = TopoDS::Edge(it.Value());
    double a, b;
    Handle(Geom_Curve) c = BRep_Tool::Curve(e, a, b);
    if (c.IsNull()) continue;
    double part = 0;
    gp_Vec2d from = flat(c->Value(a));
    for (int k = 1; k <= 64; ++k) {
      gp_Vec2d to = flat(c->Value(a + (b - a) * k / 64));
      if (from.Magnitude() > 1e-9 && to.Magnitude() > 1e-9) part += from.Angle(to);
      from = to;
    }
    turn += e.Orientation() == TopAbs_REVERSED ? -part : part;
  }
  return turn;
}

// The end of a surface at its pole, as a loop of its own: one edge of no length.
TopoDS_Wire pole_loop(BRep_Builder& bb, const TopoDS_Face& face, const Handle(Geom_SurfaceOfRevolution)& s, bool upper) {
  double u0, u1, v0, v1;
  s->Bounds(u0, u1, v0, v1);
  const double v = upper ? v1 : v0;
  TopoDS_Vertex at;
  bb.MakeVertex(at, s->Value(0, v), 1e-7);
  TopoDS_Edge e;
  bb.MakeEdge(e);
  bb.UpdateEdge(e, new Geom2d_Line(gp_Pnt2d(0, v), gp_Dir2d(1, 0)), face, 1e-7);
  bb.Range(e, u0, u1);
  bb.Degenerated(e, true);
  bb.Add(e, at.Oriented(TopAbs_FORWARD));
  bb.Add(e, at.Oriented(TopAbs_REVERSED));
  TopoDS_Wire w;
  bb.MakeWire(w);
  bb.Add(w, upper ? e.Reversed() : e);
  w.Closed(true);
  return w;
}

// Seams for every band of the shape, recorded in `context`.
void seam_bands(BRep_Builder& bb, const TopoDS_Shape& shape, const Handle(ShapeBuild_ReShape)& context) {
  std::map<const Standard_Transient*, int> on;
  auto surface = [](const TopoDS_Shape& f) {
    TopLoc_Location loc;
    return BRep_Tool::Surface(TopoDS::Face(f), loc);
  };
  for (TopExp_Explorer fx(shape, TopAbs_FACE); fx.More(); fx.Next()) ++on[surface(fx.Current()).get()];
  for (TopExp_Explorer fx(shape, TopAbs_FACE); fx.More(); fx.Next()) {
    try {
      TopoDS_Shape now = context->Apply(fx.Current());
      if (now.IsNull() || now.ShapeType() != TopAbs_FACE) continue;
      seam_band(bb, TopoDS::Face(now), on[surface(now).get()] <= 1, context);
    } catch (const Standard_Failure&) {
    }
  }
}

// `made`, when given, receives what became of each face of the stream (in its order) once the shape is repaired: the
// face itself, its replacement, or a null shape when the repair removed it.
TopoDS_Shape build(Rd& r, std::vector<TopoDS_Shape>* made = nullptr) {
  size_t kind = r.idx(3);
  size_t ns = r.idx(CAP);
  // Surfaces may refer to curves (revolution, extrusion) that come later in the stream: keep their
  // references and resolve after the curves are read.
  struct Pending {
    size_t kind;
    std::vector<double> data;
  };
  std::vector<Handle(Geom_Surface)> surfaces(ns);
  std::vector<Handle(Geom_SurfaceOfRevolution)> pole_to_pole(ns);
  std::vector<bool> unchecked_offsets(ns, false);
  std::vector<std::pair<size_t, std::vector<double>>> later;  // index, (kind, curve, origin, axis…)
  std::vector<std::pair<size_t, std::pair<size_t, double>>> offsets;
  for (size_t i = 0; i < ns; ++i) {
    size_t k = r.idx(9);
    switch (k) {
      case 0: {
        gp_Pnt o = r.p();
        gp_Dir n = r.dir(), x = r.dir();
        surfaces[i] = new Geom_Plane(frame(o, n, x));
        break;
      }
      case 1: {
        gp_Pnt o = r.p();
        gp_Dir a = r.dir(), x = r.dir();
        double rad = r.f();
        if (!(rad > 0)) throw Bad{"cylinder radius"};
        surfaces[i] = new Geom_CylindricalSurface(frame(o, a, x), rad);
        break;
      }
      case 2: {
        gp_Pnt o = r.p();
        gp_Dir a = r.dir(), x = r.dir();
        double rad = r.f(), ang = r.f();
        if (!(rad >= 0) || !(std::fabs(ang) > 1e-12 && std::fabs(ang) < M_PI / 2)) throw Bad{"cone angle"};
        surfaces[i] = new Geom_ConicalSurface(frame(o, a, x), ang, rad);
        break;
      }
      case 3: {
        gp_Pnt c = r.p();
        gp_Dir a = r.dir(), x = r.dir();
        double rad = r.f();
        if (!(rad > 0)) throw Bad{"sphere radius"};
        surfaces[i] = new Geom_SphericalSurface(frame(c, a, x), rad);
        break;
      }
      case 4: {
        gp_Pnt c = r.p();
        gp_Dir a = r.dir(), x = r.dir();
        double R = r.f(), rr = r.f();
        if (!(rr > 0 && R != 0 && (R > 0 || -R < rr))) throw Bad{"torus radii"};
        if (R < 0) {
          // XT's lemon torus has a signed major radius (published format reference, TORUS). Revolving its
          // generating circle preserves the exact same (u,v); taking abs(R) would move the fillet surface.
          gp_Dir y = a.Crossed(x);
          Handle(Geom_Circle) circle = new Geom_Circle(gp_Ax2(c.Translated(gp_Vec(x) * R), y.Reversed(), x), rr);
          surfaces[i] = new Geom_SurfaceOfRevolution(circle, gp_Ax1(c, a));
        } else {
          surfaces[i] = new Geom_ToroidalSurface(frame(c, a, x), R, rr);
        }
        if (std::fabs(R) < rr) {
          // Its circle crosses the axis. For a face that holds a pole: only the arc on this side, with the same (u, v).
          gp_Dir y = a.Crossed(x);
          Handle(Geom_Circle) circle = new Geom_Circle(gp_Ax2(c.Translated(gp_Vec(x) * R), y.Reversed(), x), rr);
          const double pole = M_PI - std::acos(R / rr);
          pole_to_pole[i] = new Geom_SurfaceOfRevolution(new Geom_TrimmedCurve(circle, -pole, pole, true, false), gp_Ax1(c, a));
        }
        break;
      }
      case 5: {
        int ud = int(r.idx(64)), vd = int(r.idx(64));
        size_t nu = r.idx(CAP), nv = r.idx(CAP);
        bool up = r.b(), vp = r.b(), rational = r.b();
        if (nu < 2 || nv < 2 || nu * nv > CAP) throw Bad{"b-surface size"};
        TColgp_Array2OfPnt poles(1, int(nu), 1, int(nv));
        for (size_t a = 0; a < nu; ++a)
          for (size_t b = 0; b < nv; ++b) poles(int(a) + 1, int(b) + 1) = r.p();
        TColStd_Array2OfReal w(1, int(nu), 1, int(nv));
        if (rational)
          for (size_t a = 0; a < nu; ++a)
            for (size_t b = 0; b < nv; ++b) w(int(a) + 1, int(b) + 1) = r.f();
        std::vector<double> uk, vk;
        std::vector<int> um, vm;
        knots(r, uk, um);
        knots(r, vk, vm);
        if (uk.empty() || vk.empty()) throw Bad{"no knots"};
        TColStd_Array1OfReal UK(1, int(uk.size())), VK(1, int(vk.size()));
        TColStd_Array1OfInteger UM(1, int(um.size())), VM(1, int(vm.size()));
        for (size_t j = 0; j < uk.size(); ++j) {
          UK(int(j) + 1) = uk[j];
          UM(int(j) + 1) = um[j];
        }
        for (size_t j = 0; j < vk.size(); ++j) {
          VK(int(j) + 1) = vk[j];
          VM(int(j) + 1) = vm[j];
        }
        // The file's periodic flag, kept for a surface stored clamped (see below).
        const bool said_up = up, said_vp = vp;
        if (up && clamped_fit(ud, size_t(poles.ColLength()), um)) up = false;
        if (vp && clamped_fit(vd, size_t(poles.RowLength()), vm)) vp = false;
        Handle(Geom_BSplineSurface) bs;
        if (rational)
          bs = new Geom_BSplineSurface(poles, w, UK, VK, UM, VM, ud, vd, up, vp);
        else
          bs = new Geom_BSplineSurface(poles, UK, VK, UM, VM, ud, vd, up, vp);
        // Parasolid stores some closed surfaces unclamped (end knots below degree + 1, not flagged periodic): the
        // surface closes up but its end pole rows differ, so OCCT takes it for open and a face going all the way round
        // gets no seam (the repair cuts it into slivers). Clamped to its own range it is the same surface, closed.
        bool uopen = !up && (um.front() <= ud || um.back() <= ud), vopen = !vp && (vm.front() <= vd || vm.back() <= vd);
        if (uopen || vopen) {
          double u0, u1, v0, v1;
          bs->Bounds(u0, u1, v0, v1);
          bs->Segment(u0, u1, v0, v1);
          // Periodic where it closes, so a face all the way round gets its seam (OCCT's repair wraps loops only there).
          try {
            if (uopen && bs->IsUClosed()) bs->SetUPeriodic();
            if (vopen && bs->IsVClosed()) bs->SetVPeriodic();
          } catch (Standard_Failure&) {
          }
        }
        // Flagged periodic but stored clamped (a revolved dome, a closed sweep): the same closed surface, made periodic
        // so a face bounded by one rim and the surface's pole gets its seam and its degenerate edge from the repair.
        if (!uopen && !vopen && ((said_up && !up) || (said_vp && !vp))) {
          try {
            if (said_up && !up && bs->IsUClosed()) bs->SetUPeriodic();
            if (said_vp && !vp && bs->IsVClosed()) bs->SetVPeriodic();
          } catch (Standard_Failure&) {
          }
        }
        if (std::getenv("SK_DEBUG_BUILD")) {
          double a0, a1, b0, b1;
          bs->Bounds(a0, a1, b0, b1);
          fprintf(stderr, "bsurf %zu said %d%d up %d vp %d uopen %d vopen %d closed %d%d periodic %d%d bounds %g %g %g %g\n", i, said_up, said_vp, up, vp, uopen, vopen,
                  bs->IsUClosed(), bs->IsVClosed(), bs->IsUPeriodic(), bs->IsVPeriodic(), a0, a1, b0, b1);
        }
        surfaces[i] = bs;
        break;
      }
      case 6: {
        size_t basis = r.idx(CAP);
        double dist = r.f();
        offsets.push_back({i, {basis, dist}});
        break;
      }
      case 7: {
        std::vector<double> v{7, double(r.idx(CAP))};
        for (int j = 0; j < 6; ++j) v.push_back(r.f());
        later.push_back({i, v});
        break;
      }
      default: {
        std::vector<double> v{8, double(r.idx(CAP))};
        for (int j = 0; j < 3; ++j) v.push_back(r.f());
        later.push_back({i, v});
        break;
      }
    }
  }
  size_t nc = r.idx(CAP);
  std::vector<Curve> curves(nc);
  for (size_t i = 0; i < nc; ++i) {
    size_t k = r.idx(6);
    if (k == 5) {
      curves[i].surface = long(r.idx(ns));
      curves[i].c2 = read_curve2(r);
    } else {
      curves[i].c3 = read_curve3(r, k);
    }
  }
  for (auto& l : later) {
    size_t ci = size_t(l.second[1]);
    if (ci >= nc || curves[ci].c3.IsNull()) throw Bad{"swept surface without a 3D curve"};
    const std::vector<double>& v = l.second;
    if (v[0] == 7) {
      gp_Vec ax(v[5], v[6], v[7]);
      if (ax.Magnitude() < 1e-300) throw Bad{"revolution axis"};
      surfaces[l.first] = new Geom_SurfaceOfRevolution(curves[ci].c3, gp_Ax1(gp_Pnt(v[2], v[3], v[4]), gp_Dir(ax)));
    } else {
      gp_Vec d(v[2], v[3], v[4]);
      if (d.Magnitude() < 1e-300) throw Bad{"extrusion direction"};
      // A closed section kept clamped (Parasolid flags it periodic): swept from a periodic copy, the surface closes up
      // round, so a face that goes all the way round gets its seam from the repair instead of a trim past the curve's
      // ends ("U parameters out of range").
      Handle(Geom_Curve) section = curves[ci].c3;
      if (Handle(Geom_BSplineCurve) bc = Handle(Geom_BSplineCurve)::DownCast(section); !bc.IsNull() && !bc->IsPeriodic() && bc->IsClosed()) {
        try {
          Handle(Geom_BSplineCurve) p = Handle(Geom_BSplineCurve)::DownCast(bc->Copy());
          p->SetPeriodic();
          section = p;
        } catch (Standard_Failure&) {
        }
      }
      surfaces[l.first] = new Geom_SurfaceOfLinearExtrusion(section, gp_Dir(d));
    }
  }
  // Offsets may stack; resolve until nothing changes.
  for (size_t pass = 0; pass < offsets.size() + 1; ++pass) {
    bool progress = false;
    for (auto& o : offsets) {
      if (!surfaces[o.first].IsNull()) continue;
      size_t b = o.second.first;
      if (b >= ns || surfaces[b].IsNull()) continue;
      // Some files include offset support surfaces that no edge or face uses. OCCT
      // refuses C0 bases because their normals may be ambiguous. Keep a placeholder
      // for dependency resolution and reject it if actual topology refers to it.
      Handle(Geom_BSplineSurface) spline = Handle(Geom_BSplineSurface)::DownCast(surfaces[b]);
      const bool c0 = !spline.IsNull() && spline->Continuity() == GeomAbs_C0;
      // Joins that only look C0 (pieces that line up, written with full knots): with those knots taken out the
      // surface is the same within a hair and smooth, and the offset is made of that copy.
      Handle(Geom_BSplineSurface) reduced = c0 ? without_c0_knots(spline) : Handle(Geom_BSplineSurface)();
      const bool smooth = c0 && (!reduced.IsNull() || ruled_c1_joins(spline) || tangent_joins(spline) || tangent_joins_single(spline));
      bool unchecked = unchecked_offsets[b] || (c0 && !smooth);
      Handle(Geom_Surface) base = reduced.IsNull() ? surfaces[b] : Handle(Geom_Surface)(reduced);
      // A real crease (C0 and not tangent): the offset is still built, each side of the crease following its own
      // normal, as the files' own app shows these bodies (whole bass drivers and chair legs of one large project were
      // left out before). OCCT checks a base's continuity only when asked to.
      // It is fitted with an ordinary B-spline first (approx_offset; see build_either for the other tries).
      if (unchecked && !unchecked_offsets[b]) {
        try {
          surfaces[o.first] = approx_offset(base, o.second.second);
          unchecked = surfaces[o.first].IsNull();
          if (unchecked) surfaces[o.first] = surfaces[b];
        } catch (Standard_Failure&) {
          surfaces[o.first] = surfaces[b];
        }
        unchecked_offsets[o.first] = unchecked;
        progress = true;
        continue;
      }
      if (unchecked) {
        surfaces[o.first] = surfaces[b];
      } else {
        // A base that isn't a B-spline (a swept or revolved C0 curve) is refused by OCCT's own check: the same
        // offset without it, as above.
        try {
          surfaces[o.first] = new Geom_OffsetSurface(base, o.second.second, smooth && reduced.IsNull());
        } catch (Standard_Failure&) {
          Handle(Geom_Surface) a = approx_offset(base, o.second.second);
          if (a.IsNull()) throw;
          surfaces[o.first] = a;
        }
      }
      unchecked_offsets[o.first] = unchecked;
      progress = true;
    }
    if (!progress) break;
  }
  for (size_t i = 0; i < ns; ++i)
    if (surfaces[i].IsNull()) throw Bad{"unresolved surface"};

  BRep_Builder bb;
  size_t nv = r.idx(CAP);
  std::vector<TopoDS_Vertex> verts(nv);
  for (size_t i = 0; i < nv; ++i) bb.MakeVertex(verts[i], r.p(), 1e-7);

  size_t ne = r.idx(CAP);
  std::vector<TopoDS_Edge> edges(ne);
  std::vector<long> edge_curve(ne, -1);
  for (size_t i = 0; i < ne; ++i) {
    long ci = r.opt();
    edge_curve[i] = ci;
    bool reversed = r.b();
    long v0 = r.opt(), v1 = r.opt();
    double tol = r.f();
    if (ci < 0 || size_t(ci) >= nc) throw Bad{"edge without a curve"};
    if ((v0 >= 0 && size_t(v0) >= nv) || (v1 >= 0 && size_t(v1) >= nv)) throw Bad{"edge vertex out of range"};
    const Curve& c = curves[size_t(ci)];
    if (!c.c3.IsNull()) {
      Handle(Geom_Curve) g = c.c3;
      if (reversed) g = g->Reversed();
      if (v0 >= 0 && v1 >= 0) {
        BRepBuilderAPI_MakeEdge me(g, verts[size_t(v0)], verts[size_t(v1)]);
        // An edge that runs on across the start of a closed curve: unless the curve is periodic, MakeEdge takes the
        // other way round between the two vertices, backwards.
        Handle(Geom_BSplineCurve) round = Handle(Geom_BSplineCurve)::DownCast(g);
        if (v0 != v1 && !round.IsNull() && !round->IsPeriodic() && round->IsClosed() && me.IsDone() &&
            (me.Edge().Orientation() == TopAbs_REVERSED ||
             BRep_Tool::Parameter(verts[size_t(v0)], me.Edge()) > BRep_Tool::Parameter(verts[size_t(v1)], me.Edge()))) {
          round = Handle(Geom_BSplineCurve)::DownCast(round->Copy());
          round->SetPeriodic();
          g = round;
          me = BRepBuilderAPI_MakeEdge(g, verts[size_t(v0)], verts[size_t(v1)]);
        }
        if (me.IsDone()) {
          edges[i] = me.Edge();
        } else {
          // A tolerant edge: its vertices sit a little off the curve's ends. Put them where they land on the curve
          // and widen their tolerance to cover the gap, as Parasolid's tolerant modelling does.
          double p[2];
          const TopoDS_Vertex* vv[2] = {&verts[size_t(v0)], &verts[size_t(v1)]};
          gp_Pnt c0 = g->Value(g->FirstParameter()), c1 = g->Value(g->LastParameter());
          if (v0 == v1 && !Precision::IsInfinite(g->FirstParameter()) && !Precision::IsInfinite(g->LastParameter()) &&
              c0.Distance(c1) < 1e-4) {
            // A closed curve round from one vertex: both ends project to the same one, so take the curve whole.
            p[0] = g->FirstParameter();
            p[1] = g->LastParameter();
            gp_Pnt at = BRep_Tool::Pnt(*vv[0]);
            double gap = std::max(at.Distance(c0), at.Distance(c1));
            if (gap > BRep_Tool::Tolerance(*vv[0])) bb.UpdateVertex(*vv[0], gap * 1.01 + 1e-7);
          } else
          for (int k = 0; k < 2; ++k) {
            gp_Pnt at = BRep_Tool::Pnt(*vv[k]);
            double gap = 0;
            if (!nearest_on_curve(g, at, p[k], gap))
              throw Bad{"could not build an edge on its curve (edge " + std::to_string(i) + ": a vertex doesn't project)"};
            if (gap > BRep_Tool::Tolerance(*vv[k])) bb.UpdateVertex(*vv[k], gap * 1.01 + 1e-7);
          }
          BRepBuilderAPI_MakeEdge me2(g, *vv[0], *vv[1], p[0], p[1]);
          if (!me2.IsDone())
            throw Bad{"could not build an edge on its curve (edge " + std::to_string(i) + ", kind " + std::to_string(int(me2.Error())) +
                      ", params " + std::to_string(p[0]) + ".." + std::to_string(p[1]) + ", curve " + g->DynamicType()->Name() + ")"};
          edges[i] = me2.Edge();
        }
      } else {
        BRepBuilderAPI_MakeEdge me(g);
        if (!me.IsDone()) throw Bad{"could not build a closed edge"};
        edges[i] = me.Edge();
      }
    } else {
      Handle(Geom2d_Curve) g2 = c.c2;
      if (reversed) g2 = g2->Reversed();
      if (unchecked_offsets[size_t(c.surface)]) throw Bad{"edge uses an offset of a C0 surface"};
      const Handle(Geom_Surface)& s = surfaces[size_t(c.surface)];
      // The vertex projection inside MakeEdge can wander onto the join the offset may not evaluate across
      // (a C0 knot's line): an exception there falls to the tolerant path below, which starts from the
      // pcurve's own parameters instead.
      BRepBuilderAPI_MakeEdge me;
      // A closed curve round from one vertex: both ends would be looked up at the same place, leaving an edge of no
      // length. The curve is taken whole.
      if (v0 >= 0 && v0 == v1) {
        const double a = g2->FirstParameter(), b = g2->LastParameter();
        auto on = [&](double t) { return s->Value(g2->Value(t).X(), g2->Value(t).Y()); };
        TopoDS_Vertex& v = verts[size_t(v0)];
        const gp_Pnt at = BRep_Tool::Pnt(v);
        const double gap = std::max(at.Distance(on(a)), at.Distance(on(b)));
        if (gap < 0.05) {
          if (gap > BRep_Tool::Tolerance(v)) bb.UpdateVertex(v, gap * 1.01 + 1e-7);
          me = BRepBuilderAPI_MakeEdge(g2, s, v, v, a, b);
        }
      }
      if (!me.IsDone()) try {
        me = (v0 >= 0 && v1 >= 0) ? BRepBuilderAPI_MakeEdge(g2, s, verts[size_t(v0)], verts[size_t(v1)]) : BRepBuilderAPI_MakeEdge(g2, s);
      } catch (Standard_Failure&) {
        if (!(v0 >= 0 && v1 >= 0)) throw;
      }
      // An edge that runs on across the start of a curve going right round the surface: MakeEdge took the other way
      // between the two vertices, backwards. The curve is carried on for a second turn instead.
      if (me.IsDone() && v0 >= 0 && v1 >= 0 && v0 != v1 &&
          (me.Edge().Orientation() == TopAbs_REVERSED ||
           BRep_Tool::Parameter(verts[size_t(v0)], me.Edge()) > BRep_Tool::Parameter(verts[size_t(v1)], me.Edge()))) {
        double a, b;
        BRep_Tool::Range(me.Edge(), a, b);
        if (Handle(Geom2d_BSplineCurve) twice = two_turns(g2, s); !twice.IsNull()) {
          BRepBuilderAPI_MakeEdge on(twice, s, verts[size_t(v0)], verts[size_t(v1)], b, a + g2->LastParameter() - g2->FirstParameter());
          if (on.IsDone()) me = on;
        }
      }
      if (me.IsDone()) {
        edges[i] = me.Edge();
      } else if (v0 >= 0 && v1 >= 0) {
        // Tolerant edge on a surface: find each vertex on the curve through the surface's (u, v), then build
        // between those parameters with the vertices' tolerance covering the gap.
        double p[2];
        const TopoDS_Vertex* vv[2] = {&verts[size_t(v0)], &verts[size_t(v1)]};
        for (int k = 0; k < 2; ++k) {
          gp_Pnt at = BRep_Tool::Pnt(*vv[k]);
          double gap = 0;
          if (!nearest_on_pcurve(g2, s, at, p[k], gap))
            throw Bad{std::string("could not build an edge on its surface: a vertex is off the curve (edge ") + std::to_string(i) + " on a " +
                      s->DynamicType()->Name() + ")"};
          if (gap > BRep_Tool::Tolerance(*vv[k])) bb.UpdateVertex(*vv[k], gap * 1.01 + 1e-7);
        }
        BRepBuilderAPI_MakeEdge me2(g2, s, *vv[0], *vv[1], p[0], p[1]);
        if (!me2.IsDone()) {
          throw Bad{std::string("could not build an edge on its surface (edge ") + std::to_string(i) + " on a " + s->DynamicType()->Name() +
                    ", error " + std::to_string(int(me2.Error())) + ")"};
        }
        edges[i] = me2.Edge();
      } else {
        throw Bad{"could not build an edge on its surface"};
      }
      BRepLib::BuildCurves3d(edges[i]);
    }
    if (tol > 0) bb.UpdateEdge(edges[i], tol);
  }

  size_t nf = r.idx(CAP);
  std::vector<TopoDS_Face> faces(nf);
  std::vector<std::pair<size_t, size_t>> given;  // (edge, its curve in this face's (u, v))
  for (size_t i = 0; i < nf; ++i) {
    size_t si = r.idx(ns);
    bool flip = r.b();
    if (unchecked_offsets[si]) throw Bad{"face uses an offset of a C0 surface"};
    size_t nl = r.idx(CAP);
    const Handle(Geom_SurfaceOfRevolution)& arc = pole_to_pole[si];
    if (nl == 0) {
      BRepBuilderAPI_MakeFace mf(arc.IsNull() ? surfaces[si] : Handle(Geom_Surface)(arc), 1e-7);
      if (!mf.IsDone()) throw Bad{"could not bound a closed face"};
      faces[i] = mf.Face();
    } else {
      bb.MakeFace(faces[i], surfaces[si], 1e-7);
      for (size_t l = 0; l < nl; ++l) {
        size_t nfin = r.idx(CAP);
        TopoDS_Wire w;
        bb.MakeWire(w);
        for (size_t k = 0; k < nfin; ++k) {
          size_t e = r.idx(ne);
          bool forward = r.b();
          long pc = r.opt();
          if (pc >= 0 && size_t(pc) < nc) given.push_back({e, size_t(pc)});
          TopoDS_Edge ed = edges[e];
          // MakeEdge may return a reversed edge when the vertex order opposes its curve.
          // Compose the fin and face senses with that orientation instead of replacing it.
          if (forward == flip) ed.Reverse();
          bb.Add(w, ed);
        }
        w.Closed(true);
        bb.Add(faces[i], w);
        if (nl != 1 || arc.IsNull()) continue;
        // The face lies to the left of its loop, so the way round tells which pole it holds.
        const double turn = turns_round(w, arc->Axis());
        if (std::fabs(turn) < M_PI) continue;
        bb.UpdateFace(faces[i], arc, TopLoc_Location(), 1e-7);
        // A cut from the rim to the pole and back, as this kernel writes such a face, is made anew by the repair.
        TopoDS_Wire rim;
        bb.MakeWire(rim);
        for (TopoDS_Iterator it(w); it.More(); it.Next()) {
          int uses = 0;
          for (TopoDS_Iterator other(w); other.More(); other.Next()) uses += other.Value().IsSame(it.Value());
          if (uses == 1) bb.Add(rim, it.Value());
        }
        rim.Closed(true);
        bb.Remove(faces[i], w);
        bb.Add(faces[i], rim);
        bb.Add(faces[i], pole_loop(bb, faces[i], arc, turn > 0));
        given.clear();
      }
      // The file's own curves of the edges in this face's (u, v), so the kernel needn't project the edges (slow on
      // spline surfaces). Not for an edge the face uses twice (a seam needs two).
      for (auto& g : given) {
        const Curve& c = curves[g.second];
        if (c.c2.IsNull() || c.surface != long(si) || edge_curve[g.first] == long(g.second)) continue;
        if (std::count_if(given.begin(), given.end(), [&](const std::pair<size_t, size_t>& o) { return o.first == g.first; }) > 1) continue;
        attach_pcurve(bb, edges[g.first], faces[i], surfaces[si], c.c2);
      }
      given.clear();
    }
    if (flip) faces[i].Reverse();
  }

  size_t nsh = r.idx(CAP);
  std::vector<TopoDS_Shell> shells;
  for (size_t i = 0; i < nsh; ++i) {
    size_t n = r.idx(CAP);
    TopoDS_Shell sh;
    bb.MakeShell(sh);
    for (size_t k = 0; k < n; ++k) bb.Add(sh, faces[r.idx(nf)]);
    shells.push_back(sh);
  }
  TopoDS_Shape result;
  if (kind == 0) {
    TopoDS_Solid so;
    bb.MakeSolid(so);
    for (auto& sh : shells) {
      sh.Closed(true);
      bb.Add(so, sh);
    }
    result = so;
  } else {
    TopoDS_Compound co;
    bb.MakeCompound(co);
    if (kind == 2) {
      for (auto& edge : edges) bb.Add(co, edge);
      if (edges.empty()) for (auto& vertex : verts) bb.Add(co, vertex);
    } else {
      for (auto& sh : shells) bb.Add(co, sh);
    }
    result = co;
  }
  pcurves_by_marching(bb, result);
  if (std::getenv("SK_DEBUG_BUILD")) {
    int fi = 0;
    for (TopExp_Explorer fx(result, TopAbs_FACE); fx.More(); fx.Next(), ++fi) {
      TopoDS_Face face = TopoDS::Face(fx.Current());
      for (TopExp_Explorer wx(face, TopAbs_WIRE); wx.More(); wx.Next())
        for (BRepTools_WireExplorer we(TopoDS::Wire(wx.Current()), face); we.More(); we.Next()) {
          double a, b;
          Handle(Geom2d_Curve) pc = BRep_Tool::CurveOnSurface(we.Current(), face, a, b);
          if (pc.IsNull()) { fprintf(stderr, "uv face %d: edge without pcurve\n", fi); continue; }
          bool rev = we.Current().Orientation() == TopAbs_REVERSED;
          gp_Pnt2d p0 = pc->Value(rev ? b : a), p1 = pc->Value(rev ? a : b);
          fprintf(stderr, "uv face %d: (%.4f %.4f) -> (%.4f %.4f)%s\n", fi, p0.X(), p0.Y(), p1.X(), p1.Y(), rev ? " rev" : "");
        }
    }
    TopTools_IndexedMapOfShape fm;
    TopExp::MapShapes(result, TopAbs_FACE, fm);
    BRepCheck_Analyzer an(result);
    for (int i = 1; i <= fm.Extent(); ++i) {
      const Handle(BRepCheck_Result)& res = an.Result(fm(i));
      if (res.IsNull()) continue;
      for (res->InitContextIterator(); res->MoreShapeInContext(); res->NextShapeInContext())
        for (auto it = res->StatusOnShape().begin(); it != res->StatusOnShape().end(); ++it)
          if (*it != BRepCheck_NoError) fprintf(stderr, "face %d: status %d\n", i - 1, int(*it));
      for (auto it = res->Status().begin(); it != res->Status().end(); ++it)
        if (*it != BRepCheck_NoError) fprintf(stderr, "face %d: own status %d\n", i - 1, int(*it));
    }
    TopTools_IndexedMapOfShape em;
    TopExp::MapShapes(result, TopAbs_EDGE, em);
    for (int i = 1; i <= em.Extent(); ++i) {
      const Handle(BRepCheck_Result)& res = an.Result(em(i));
      if (res.IsNull()) continue;
      for (auto it = res->Status().begin(); it != res->Status().end(); ++it)
        if (*it != BRepCheck_NoError) fprintf(stderr, "edge %d: status %d\n", i - 1, int(*it));
    }
    fprintf(stderr, "valid before fix: %d\n", int(an.IsValid()));
  }
  Handle(ShapeBuild_ReShape) context = new ShapeBuild_ReShape;
  // The file's (u, v) curves and the curves in space agree only roughly until here; cuts need them to.
  BRepLib::SameParameter(result, 1e-6);
  seam_bands(bb, result, context);
  ShapeFix_Shape fix(result);
  fix.SetContext(context);
  fix.SetPrecision(1e-7);
  fix.SetMaxTolerance(1e-2);
  // The curves in (u, v) already run on from edge to edge round each loop (pcurves_by_marching), across seams too.
  // The repair's own shifting moved a correct loop across a cylinder's seam a period apart and left it open.
  fix.FixWireTool()->FixShiftedMode() = 0;
  fix.Perform();
  result = fix.Shape();
  BRepLib::SameParameter(result, 1e-6);
  gather_loops(bb, result);
  bring_home(bb, result);
  if (std::getenv("SK_DEBUG_BUILD")) {
    BRepCheck_Analyzer an(result);
    for (TopAbs_ShapeEnum ty : {TopAbs_VERTEX, TopAbs_EDGE, TopAbs_WIRE, TopAbs_FACE, TopAbs_SHELL, TopAbs_SOLID}) {
      TopTools_IndexedMapOfShape fm;
      TopExp::MapShapes(result, ty, fm);
      for (int i = 1; i <= fm.Extent(); ++i) {
        const Handle(BRepCheck_Result)& res = an.Result(fm(i));
        if (res.IsNull()) continue;
        for (auto it = res->Status().begin(); it != res->Status().end(); ++it)
          if (*it != BRepCheck_NoError) fprintf(stderr, "after fix: type %d #%d: own status %d\n", int(ty), i - 1, int(*it));
        for (res->InitContextIterator(); res->MoreShapeInContext(); res->NextShapeInContext())
          for (auto it = res->StatusOnShape().begin(); it != res->StatusOnShape().end(); ++it)
            if (*it != BRepCheck_NoError) fprintf(stderr, "after fix: type %d #%d: status %d\n", int(ty), i - 1, int(*it));
      }
    }
    fprintf(stderr, "valid after fix: %d\n", int(an.IsValid()));
  }
  if (kind == 0) {
    GProp_GProps g;
    BRepGProp::VolumeProperties(result, g);
    if (g.Mass() < 0) result.Reverse();
  }
  if (made) {
    made->clear();
    for (const TopoDS_Face& f : faces) made->push_back(context->Value(f));
  }
  return result;
}

// ---- OCCT → stream -------------------------------------------------------------------------------

struct Wr {
  std::vector<double> d;
  void f(double v) { d.push_back(v); }
  void n(size_t v) { d.push_back(double(v)); }
  void b(bool v) { d.push_back(v ? 1.0 : 0.0); }
  void p(const gp_Pnt& v) {
    f(v.X());
    f(v.Y());
    f(v.Z());
  }
  void v(const gp_Dir& v) {
    f(v.X());
    f(v.Y());
    f(v.Z());
  }
};

void write_knots(Wr& w, const TColStd_Array1OfReal& k, const TColStd_Array1OfInteger& m) {
  w.n(size_t(k.Length()));
  for (int i = k.Lower(); i <= k.Upper(); ++i) w.f(k(i));
  for (int i = m.Lower(); i <= m.Upper(); ++i) w.n(size_t(m(i)));
}

void write_bcurve(Wr& w, Handle(Geom_BSplineCurve) c) {
  if (c->IsPeriodic()) {
    c = Handle(Geom_BSplineCurve)::DownCast(c->Copy());
    c->SetNotPeriodic();
  }
  w.n(3);
  w.n(size_t(c->Degree()));
  w.n(size_t(c->NbPoles()));
  w.b(false);
  w.b(c->IsRational());
  for (int i = 1; i <= c->NbPoles(); ++i) w.p(c->Pole(i));
  if (c->IsRational())
    for (int i = 1; i <= c->NbPoles(); ++i) w.f(c->Weight(i));
  write_knots(w, c->Knots(), c->Multiplicities());
}

// An edge's 3D curve, in the edge's forward direction.
void write_curve(Wr& w, const TopoDS_Edge& e) {
  double f, l;
  Handle(Geom_Curve) c = BRep_Tool::Curve(e, f, l);  // with the edge's location applied
  if (c.IsNull()) throw Bad{"edge without a 3D curve"};
  GeomAdaptor_Curve a(c, f, l);
  switch (a.GetType()) {
    case GeomAbs_Line: {
      gp_Lin li = a.Line();
      w.n(0);
      w.p(li.Location());
      w.v(li.Direction());
      return;
    }
    case GeomAbs_Circle: {
      gp_Circ ci = a.Circle();
      w.n(1);
      w.p(ci.Location());
      w.v(ci.Axis().Direction());
      w.v(ci.XAxis().Direction());
      w.f(ci.Radius());
      return;
    }
    case GeomAbs_Ellipse: {
      gp_Elips el = a.Ellipse();
      w.n(2);
      w.p(el.Location());
      w.v(el.Axis().Direction());
      w.v(el.XAxis().Direction());
      w.f(el.MajorRadius());
      w.f(el.MinorRadius());
      return;
    }
    default:
      break;
  }
  Handle(Geom_BSplineCurve) bs;
  try {
    bs = GeomConvert::CurveToBSplineCurve(new Geom_TrimmedCurve(c, f, l));
  } catch (const Standard_Failure&) {
    bs.Nullify();
  }
  if (bs.IsNull()) {
    GeomConvert_ApproxCurve ap(new Geom_TrimmedCurve(c, f, l), 1e-6, GeomAbs_C2, 200, 9);
    if (!ap.HasResult()) throw Bad{"could not convert an edge curve"};
    bs = ap.Curve();
  }
  write_bcurve(w, bs);
}

// A face's surface; returns true when its natural normal is opposite to OCCT's surface normal (left-handed frame).
bool write_surface(Wr& w, const TopoDS_Face& face) {
  Handle(Geom_Surface) s = BRep_Tool::Surface(face);  // located
  if (s.IsNull()) throw Bad{"face without a surface"};
  while (s->IsKind(STANDARD_TYPE(Geom_RectangularTrimmedSurface)))
    s = Handle(Geom_RectangularTrimmedSurface)::DownCast(s)->BasisSurface();
  // Preserve a lemon torus as an exact torus on export, including its parametrization. The generic adaptor
  // recognizes a revolved circle geometrically but can choose a different parameter frame.
  Handle(Geom_SurfaceOfRevolution) rev = Handle(Geom_SurfaceOfRevolution)::DownCast(s);
  if (!rev.IsNull()) {
    Handle(Geom_Curve) spun = rev->BasisCurve();
    if (Handle(Geom_TrimmedCurve) part = Handle(Geom_TrimmedCurve)::DownCast(spun); !part.IsNull()) spun = part->BasisCurve();
    Handle(Geom_Circle) circle = Handle(Geom_Circle)::DownCast(spun);
    if (!circle.IsNull()) {
      gp_Ax1 axis = rev->Axis();
      gp_Dir x = circle->Position().XDirection();
      gp_Vec delta(axis.Location(), circle->Location());
      gp_Pnt center = axis.Location().Translated(gp_Vec(axis.Direction()) * delta.Dot(gp_Vec(axis.Direction())));
      gp_Vec radial(center, circle->Location());
      double major = radial.Dot(gp_Vec(x));
      if (major < circle->Radius() && std::abs(major) > 1e-7 && std::abs(x.Dot(axis.Direction())) < 1e-10 &&
          circle->Position().YDirection().Dot(axis.Direction()) > 1 - 1e-10 &&
          (radial - gp_Vec(x) * major).Magnitude() < 1e-7) {
        w.n(4);
        w.p(center);
        w.v(axis.Direction());
        w.v(x);
        w.f(major);
        w.f(circle->Radius());
        return false;
      }
    }
  }
  GeomAdaptor_Surface a(s);
  auto frame_out = [&](const gp_Ax3& ax) {
    w.p(ax.Location());
    w.v(ax.Direction());
    w.v(ax.XDirection());
    return !ax.Direct();
  };
  switch (a.GetType()) {
    case GeomAbs_Plane: {
      w.n(0);
      return frame_out(a.Plane().Position());
    }
    case GeomAbs_Cylinder: {
      gp_Cylinder c = a.Cylinder();
      w.n(1);
      bool lh = frame_out(c.Position());
      w.f(c.Radius());
      return lh;
    }
    case GeomAbs_Cone: {
      gp_Cone c = a.Cone();
      w.n(2);
      bool lh = frame_out(c.Position());
      w.f(c.RefRadius());
      w.f(c.SemiAngle());
      return lh;
    }
    case GeomAbs_Sphere: {
      gp_Sphere c = a.Sphere();
      w.n(3);
      bool lh = frame_out(c.Position());
      w.f(c.Radius());
      return lh;
    }
    case GeomAbs_Torus: {
      gp_Torus c = a.Torus();
      w.n(4);
      bool lh = frame_out(c.Position());
      w.f(c.MajorRadius());
      w.f(c.MinorRadius());
      return lh;
    }
    default:
      break;
  }
  Handle(Geom_BSplineSurface) bs = Handle(Geom_BSplineSurface)::DownCast(s);
  if (bs.IsNull()) {
    double u0, u1, v0, v1;
    BRepTools::UVBounds(face, u0, u1, v0, v1);
    Handle(Geom_Surface) t = s;
    if (!Precision::IsInfinite(u0) && !Precision::IsInfinite(v0) && !Precision::IsInfinite(u1) && !Precision::IsInfinite(v1)) {
      double du = (u1 - u0) * 0.01, dv = (v1 - v0) * 0.01;
      double U0, U1, V0, V1;
      s->Bounds(U0, U1, V0, V1);
      try {
        t = new Geom_RectangularTrimmedSurface(s, std::max(u0 - du, U0), std::min(u1 + du, U1), std::max(v0 - dv, V0), std::min(v1 + dv, V1));
      } catch (const Standard_Failure&) {
        t = s;
      }
    }
    try {
      bs = GeomConvert::SurfaceToBSplineSurface(t);
    } catch (const Standard_Failure&) {
      bs.Nullify();
    }
    if (bs.IsNull()) {
      GeomConvert_ApproxSurface ap(t, 1e-6, GeomAbs_C1, GeomAbs_C1, 9, 9, 200, 0);
      if (!ap.HasResult()) throw Bad{"could not convert a face surface"};
      bs = ap.Surface();
    }
  } else {
    bs = Handle(Geom_BSplineSurface)::DownCast(bs->Copy());
  }
  if (bs->IsUPeriodic()) bs->SetUNotPeriodic();
  if (bs->IsVPeriodic()) bs->SetVNotPeriodic();
  w.n(5);
  w.n(size_t(bs->UDegree()));
  w.n(size_t(bs->VDegree()));
  w.n(size_t(bs->NbUPoles()));
  w.n(size_t(bs->NbVPoles()));
  w.b(false);
  w.b(false);
  bool rational = bs->IsURational() || bs->IsVRational();
  w.b(rational);
  for (int i = 1; i <= bs->NbUPoles(); ++i)
    for (int j = 1; j <= bs->NbVPoles(); ++j) w.p(bs->Pole(i, j));
  if (rational)
    for (int i = 1; i <= bs->NbUPoles(); ++i)
      for (int j = 1; j <= bs->NbVPoles(); ++j) w.f(bs->Weight(i, j));
  write_knots(w, bs->UKnots(), bs->UMultiplicities());
  write_knots(w, bs->VKnots(), bs->VMultiplicities());
  return false;
}

std::vector<double> describe(const TopoDS_Shape& shape) {
  TopTools_IndexedMapOfShape faces, edges, verts;
  TopExp::MapShapes(shape, TopAbs_FACE, faces);
  TopExp::MapShapes(shape, TopAbs_EDGE, edges);
  TopExp::MapShapes(shape, TopAbs_VERTEX, verts);
  Wr w;
  bool solid = false;
  for (TopExp_Explorer ex(shape, TopAbs_SOLID); ex.More(); ex.Next()) solid = true;
  w.n(solid ? 0 : (faces.Extent() > 0 ? 1 : 2));
  std::vector<bool> lefty(size_t(faces.Extent()) + 1, false);
  w.n(size_t(faces.Extent()));
  for (int i = 1; i <= faces.Extent(); ++i) lefty[size_t(i)] = write_surface(w, TopoDS::Face(faces(i)));
  // One curve per non-degenerate edge, in the same order as the edges.
  std::vector<long> curve_of(size_t(edges.Extent()) + 1, -1);
  size_t ncurves = 0;
  for (int i = 1; i <= edges.Extent(); ++i)
    if (!BRep_Tool::Degenerated(TopoDS::Edge(edges(i)))) curve_of[size_t(i)] = long(ncurves++);
  w.n(ncurves);
  for (int i = 1; i <= edges.Extent(); ++i)
    if (curve_of[size_t(i)] >= 0) write_curve(w, TopoDS::Edge(edges(i).Oriented(TopAbs_FORWARD)));
  w.n(size_t(verts.Extent()));
  for (int i = 1; i <= verts.Extent(); ++i) w.p(BRep_Tool::Pnt(TopoDS::Vertex(verts(i))));
  w.n(ncurves);
  std::vector<long> edge_index(size_t(edges.Extent()) + 1, -1);
  for (int i = 1; i <= edges.Extent(); ++i) {
    if (curve_of[size_t(i)] < 0) continue;
    TopoDS_Edge e = TopoDS::Edge(edges(i).Oriented(TopAbs_FORWARD));
    edge_index[size_t(i)] = curve_of[size_t(i)];
    TopoDS_Vertex a = TopExp::FirstVertex(e), b = TopExp::LastVertex(e);
    w.n(size_t(curve_of[size_t(i)]));
    w.b(false);
    w.f(a.IsNull() ? -1.0 : double(verts.FindIndex(a) - 1));
    w.f(b.IsNull() ? -1.0 : double(verts.FindIndex(b) - 1));
    double tol = BRep_Tool::Tolerance(e);
    w.f(tol > 1e-5 ? tol : -1.0);
  }
  // Faces as they sit in the shape (orientation composed), loops through the wire explorer.
  std::vector<std::vector<size_t>> shells;
  TopTools_IndexedMapOfShape seen;
  std::vector<std::vector<double>> face_streams(size_t(faces.Extent()) + 1);
  // Faces outside any shell (a mesh's triangles, loose faces of a compound) are grouped into shells of their
  // own by shared edges, so none is left out.
  std::vector<TopoDS_Shape> groups;
  for (TopExp_Explorer sx(shape, TopAbs_SHELL); sx.More(); sx.Next()) groups.push_back(sx.Current());
  {
    TopTools_IndexedMapOfShape in_shells;
    for (auto& g : groups) TopExp::MapShapes(g, TopAbs_FACE, in_shells);
    std::vector<int> loose;
    for (TopExp_Explorer fx(shape, TopAbs_FACE, TopAbs_SHELL); fx.More(); fx.Next())
      if (!in_shells.Contains(fx.Current())) loose.push_back(faces.FindIndex(fx.Current()));
    if (!loose.empty()) {
      std::vector<int> parent(size_t(faces.Extent()) + 1);
      for (size_t i = 0; i < parent.size(); ++i) parent[i] = int(i);
      std::function<int(int)> root = [&](int x) { return parent[size_t(x)] == x ? x : parent[size_t(x)] = root(parent[size_t(x)]); };
      std::map<int, int> first_on_edge;
      for (int fi : loose) {
        if (fi <= 0) continue;
        for (TopExp_Explorer ex(faces(fi), TopAbs_EDGE); ex.More(); ex.Next()) {
          int ei = edges.FindIndex(ex.Current());
          auto it = first_on_edge.find(ei);
          if (it == first_on_edge.end()) first_on_edge[ei] = fi;
          else parent[size_t(root(fi))] = root(it->second);
        }
      }
      std::map<int, TopoDS_Compound> by_root;
      BRep_Builder bb;
      for (TopExp_Explorer fx(shape, TopAbs_FACE, TopAbs_SHELL); fx.More(); fx.Next()) {
        int fi = faces.FindIndex(fx.Current());
        if (fi <= 0 || in_shells.Contains(fx.Current())) continue;
        auto it = by_root.find(root(fi));
        if (it == by_root.end()) {
          TopoDS_Compound c;
          bb.MakeCompound(c);
          it = by_root.emplace(root(fi), c).first;
        }
        bb.Add(it->second, fx.Current());
      }
      for (auto& kv : by_root) groups.push_back(kv.second);
    }
  }
  for (auto& group : groups) {
    std::vector<size_t> sh;
    for (TopExp_Explorer fx(group, TopAbs_FACE); fx.More(); fx.Next()) {
      TopoDS_Face face = TopoDS::Face(fx.Current());
      int fi = faces.FindIndex(face);
      if (fi <= 0 || seen.Contains(face)) continue;
      seen.Add(face);
      sh.push_back(size_t(fi - 1));
      Wr fw;
      fw.n(size_t(fi - 1));
      fw.b((face.Orientation() == TopAbs_REVERSED) != lefty[size_t(fi)]);
      std::vector<std::vector<std::pair<size_t, bool>>> loops;
      for (TopExp_Explorer wx(face, TopAbs_WIRE); wx.More(); wx.Next()) {
        std::vector<std::pair<size_t, bool>> fins;
        for (BRepTools_WireExplorer we(TopoDS::Wire(wx.Current()), face); we.More(); we.Next()) {
          const TopoDS_Edge& e = we.Current();
          int ei = edges.FindIndex(e);
          if (ei <= 0 || edge_index[size_t(ei)] < 0) continue;
          fins.push_back({size_t(edge_index[size_t(ei)]), e.Orientation() == TopAbs_FORWARD});
        }
        if (!fins.empty()) loops.push_back(fins);
      }
      fw.n(loops.size());
      for (auto& l : loops) {
        fw.n(l.size());
        for (auto& fin : l) {
          fw.n(fin.first);
          fw.b(fin.second);
          fw.f(-1.0);
        }
      }
      face_streams[size_t(fi)] = fw.d;
    }
    if (!sh.empty()) shells.push_back(sh);
  }
  w.n(seen.Extent());
  for (auto& sh : shells)
    for (size_t fi : sh) w.d.insert(w.d.end(), face_streams[fi + 1].begin(), face_streams[fi + 1].end());
  // Shells refer to positions in the face list just written.
  w.n(shells.size());
  size_t at = 0;
  for (auto& sh : shells) {
    w.n(sh.size());
    for (size_t k = 0; k < sh.size(); ++k) w.n(at++);
  }
  return w.d;
}

template <class F>
int catching_b(F& f) {
  try {
    sk_quiet_external();
    return f();
  } catch (const Bad& b) {
    return sk_fail_external(b.why.c_str());
  } catch (const Standard_Failure& e) {
    return sk_fail_external(e.GetMessageString());
  } catch (const std::exception& e) {
    return sk_fail_external(e.what());
  } catch (...) {
    return sk_fail_external(kFailed);
  }
}

template <class F>
int guard_b(F&& f) {
  int faulted = 0;
  const int code = sk_protect([](void* p) { return catching_b(*static_cast<std::remove_reference_t<F>*>(p)); }, &f, &faulted);
  return faulted ? sk_fail_external(kFailed) : code;
}

}  // namespace

// Whether every face on a creased offset keeps its trim within the surface's own parameter range: past it a B-spline
// runs off (one face came out at 10^36 mm², and meshing it never ended).
static bool creased_faces_in_range(const TopoDS_Shape& shape) {
  if (g_creased.empty()) return true;
  // The body's edges bound it; a face whose surface strays well past them over its own trim has run off (an offset
  // turning inside out on a tight crease made a tweeter face of 3·10^9 mm²).
  Bnd_Box edges;
  for (TopExp_Explorer ex(shape, TopAbs_EDGE); ex.More(); ex.Next()) BRepBndLib::Add(ex.Current(), edges, Standard_False);
  if (edges.IsVoid()) return false;
  edges.Enlarge(0.25 * std::sqrt(edges.SquareExtent()) + 1.0);
  for (TopExp_Explorer ex(shape, TopAbs_FACE); ex.More(); ex.Next()) {
    const TopoDS_Face& f = TopoDS::Face(ex.Current());
    TopLoc_Location loc;
    Handle(Geom_Surface) surf = BRep_Tool::Surface(f, loc);
    if (std::find(g_creased.begin(), g_creased.end(), surf) == g_creased.end()) continue;
    double u0, u1, v0, v1, fu0, fu1, fv0, fv1;
    surf->Bounds(u0, u1, v0, v1);
    BRepTools::UVBounds(f, fu0, fu1, fv0, fv1);
    const double su = 1e-3 * (u1 - u0), sv = 1e-3 * (v1 - v0);
    // A periodic direction wraps (a revolved face's seam) and has no edge to run off.
    const bool u_out = !surf->IsUPeriodic() && (fu0 < u0 - su || fu1 > u1 + su);
    const bool v_out = !surf->IsVPeriodic() && (fv0 < v0 - sv || fv1 > v1 + sv);
    if (u_out || v_out) return false;
    for (int i = 0; i <= 12; ++i) {
      for (int j = 0; j <= 12; ++j) {
        try {
          if (edges.IsOut(surf->Value(fu0 + (fu1 - fu0) * i / 12.0, fv0 + (fv1 - fv0) * j / 12.0).Transformed(loc.Transformation()))) return false;
        } catch (Standard_Failure&) {
        }
      }
    }
  }
  return true;
}

// A circle turned round an axis that cuts it in two: each arc makes a surface of its own, closed where it meets the axis
// (an apple and the lemon inside it). Written as the whole circle, nothing but the face's corners tells which one is meant.
struct CrossedTurn {
  gp_Ax1 axis;
  Handle(Geom_Circle) circle;
  double pole = 0;  // the arc on the center's side of the axis runs from -pole to pole, the other one on from there
};

static bool crossed_turn(const Handle(StepGeom_Surface)& step, const StepData_Factors& units, CrossedTurn& out) {
  if (step.IsNull() || !(step->IsKind(STANDARD_TYPE(StepGeom_SurfaceOfRevolution)) || step->IsKind(STANDARD_TYPE(StepGeom_ToroidalSurface))))
    return false;
  if (Handle(StepGeom_ToroidalSurface) t = Handle(StepGeom_ToroidalSurface)::DownCast(step); !t.IsNull() && !(t->MajorRadius() < t->MinorRadius()))
    return false;
  Handle(Geom_Surface) s = StepToGeom::MakeSurface(step, units);
  if (Handle(Geom_ToroidalSurface) torus = Handle(Geom_ToroidalSurface)::DownCast(s); !torus.IsNull()) {
    out.axis = torus->Axis();
    out.circle = Handle(Geom_Circle)::DownCast(torus->UIso(0));
  } else if (Handle(Geom_SurfaceOfRevolution) rev = Handle(Geom_SurfaceOfRevolution)::DownCast(s); !rev.IsNull()) {
    out.axis = rev->Axis();
    out.circle = Handle(Geom_Circle)::DownCast(rev->BasisCurve());
  }
  if (out.circle.IsNull()) return false;
  const double r = out.circle->Radius(), slack = 1e-6 * r;
  const gp_Vec along(out.axis.Direction()), from(out.axis.Location(), out.circle->Location());
  const gp_Vec away = from - along * from.Dot(along);
  const double d = away.Magnitude();
  // The axis runs through the circle, off its center, in its plane.
  if (!(d > slack && d < r - slack)) return false;
  if (std::fabs(along.Dot(gp_Vec(out.circle->Axis().Direction()))) > 1e-7 || std::fabs(away.Dot(gp_Vec(out.circle->Axis().Direction()))) > slack) return false;
  out.pole = M_PI - std::acos(d / r);
  // Measured from the direction away from the axis.
  const gp_Ax2 at = out.circle->Position();
  out.circle = new Geom_Circle(gp_Ax2(at.Location(), at.Direction(), gp_Dir(away)), r);
  return true;
}

// Which arc the face's corners lie on: 1 the one on the center's side, -1 the other, 0 when they don't say.
static int arc_of_face(const CrossedTurn& c, const Handle(StepShape_FaceSurface)& face, double mm_per_unit) {
  const double r = c.circle->Radius();
  const gp_Vec along(c.axis.Direction()), from(c.axis.Location(), c.circle->Location());
  const double z0 = from.Dot(along), d = (from - along * z0).Magnitude();
  int votes[2] = {0, 0};
  for (int b = 1; b <= face->NbBounds(); ++b) {
    Handle(StepShape_EdgeLoop) loop = Handle(StepShape_EdgeLoop)::DownCast(face->BoundsValue(b)->Bound());
    for (int e = 1; !loop.IsNull() && e <= loop->NbEdgeList(); ++e) {
      Handle(StepShape_Edge) edge = loop->EdgeListValue(e)->EdgeElement();
      for (const Handle(StepShape_Vertex)& end : {edge->EdgeStart(), edge->EdgeEnd()}) {
        Handle(StepShape_VertexPoint) v = Handle(StepShape_VertexPoint)::DownCast(end);
        Handle(StepGeom_CartesianPoint) p = v.IsNull() ? nullptr : Handle(StepGeom_CartesianPoint)::DownCast(v->VertexGeometry());
        if (p.IsNull() || p->NbCoordinates() != 3) continue;
        const gp_Pnt q = gp_Pnt(p->CoordinatesValue(1), p->CoordinatesValue(2), p->CoordinatesValue(3)).Scaled(gp::Origin(), mm_per_unit);
        const gp_Vec w(c.axis.Location(), q);
        const double z = w.Dot(along), rho = (w - along * z).Magnitude();
        const double off_outer = std::fabs(std::hypot(rho - d, z - z0) - r), off_inner = std::fabs(std::hypot(rho + d, z - z0) - r);
        // On the axis it is on both.
        if (std::min(off_outer, off_inner) < 1e-3 * r && std::fabs(off_outer - off_inner) > 4 * std::min(off_outer, off_inner) + 1e-9 * r) ++votes[off_outer < off_inner ? 0 : 1];
      }
    }
  }
  return votes[0] > 0 && votes[1] == 0 ? 1 : votes[1] > 0 && votes[0] == 0 ? -1 : 0;
}

// Whether a face of the STEP file may lie on such a surface.
bool sk_has_step_crossed_turns(const Handle(StepData_StepModel)& model) {
  for (int i = 1; !model.IsNull() && i <= model->NbEntities(); ++i) {
    const Handle(Standard_Transient)& e = model->Value(i);
    if (Handle(StepGeom_ToroidalSurface) t = Handle(StepGeom_ToroidalSurface)::DownCast(e); !t.IsNull() && t->MajorRadius() < t->MinorRadius()) return true;
    if (Handle(StepGeom_SurfaceOfRevolution) s = Handle(StepGeom_SurfaceOfRevolution)::DownCast(e);
        !s.IsNull() && !s->SweptCurve().IsNull() && s->SweptCurve()->IsKind(STANDARD_TYPE(StepGeom_Circle)))
      return true;
  }
  return false;
}

// Faces on a circle turned round an axis that crosses it get only the arc they lie on, as an exact spline: with the
// whole circle OCCT takes the wrong side of the point where the surface meets the axis, and the part swells or shrinks.
void sk_cut_step_crossed_turns(const Handle(StepData_StepModel)& model, double mm_per_unit, double radians_per_unit) {
  if (model.IsNull()) return;
  StepData_Factors units;
  units.InitializeFactors(mm_per_unit, radians_per_unit, 1.0);
  std::map<std::pair<const Standard_Transient*, int>, Handle(StepGeom_Surface)> made;
  for (int i = 1; i <= model->NbEntities(); ++i) {
    Handle(StepShape_FaceSurface) face = Handle(StepShape_FaceSurface)::DownCast(model->Value(i));
    if (face.IsNull()) continue;
    try {
      const Handle(StepGeom_Surface) was = face->FaceGeometry();
      CrossedTurn c;
      if (!crossed_turn(was, units, c)) continue;
      const int side = arc_of_face(c, face, mm_per_unit);
      if (side == 0) continue;
      auto at = made.find({was.get(), side});
      if (at == made.end()) {
        const double a = side > 0 ? -c.pole : c.pole, z = side > 0 ? c.pole : 2 * M_PI - c.pole;
        Handle(Geom_Curve) arc = GeomConvert::CurveToBSplineCurve(new Geom_TrimmedCurve(c.circle, a, z, true, false), Convert_QuasiAngular);
        GeomToStep_MakeSurface step(new Geom_SurfaceOfRevolution(arc, c.axis), units);
        at = made.emplace(std::make_pair((const Standard_Transient*)was.get(), side), step.IsDone() ? step.Value() : Handle(StepGeom_Surface)()).first;
      }
      if (!at->second.IsNull()) face->SetFaceGeometry(at->second);
    } catch (const Standard_Failure&) {
    }
  }
}

// Whether a face of the STEP file lies on an offset surface.
bool sk_has_step_offsets(const Handle(StepData_StepModel)& model) {
  for (int i = 1; !model.IsNull() && i <= model->NbEntities(); ++i)
    if (model->Value(i)->IsKind(STANDARD_TYPE(StepGeom_OffsetSurface))) return true;
  return false;
}

// An extrusion runs on for ever: the part of it the face reaches (its corners, with room around them), as a B-spline.
static Handle(Geom_Surface) within_face(const Handle(Geom_SurfaceOfLinearExtrusion)& s, const Handle(StepShape_FaceSurface)& face,
                                        double mm_per_unit) {
  const gp_Vec along(s->Direction());
  Bnd_Box corners, profile;
  for (int b = 1; b <= face->NbBounds(); ++b) {
    Handle(StepShape_EdgeLoop) loop = Handle(StepShape_EdgeLoop)::DownCast(face->BoundsValue(b)->Bound());
    for (int e = 1; !loop.IsNull() && e <= loop->NbEdgeList(); ++e) {
      Handle(StepShape_Edge) edge = loop->EdgeListValue(e)->EdgeElement();
      for (const Handle(StepShape_Vertex)& end : {edge->EdgeStart(), edge->EdgeEnd()}) {
        Handle(StepShape_VertexPoint) v = Handle(StepShape_VertexPoint)::DownCast(end);
        Handle(StepGeom_CartesianPoint) p = v.IsNull() ? nullptr : Handle(StepGeom_CartesianPoint)::DownCast(v->VertexGeometry());
        if (!p.IsNull() && p->NbCoordinates() == 3)
          corners.Add(gp_Pnt(p->CoordinatesValue(1), p->CoordinatesValue(2), p->CoordinatesValue(3)).Scaled(gp::Origin(), mm_per_unit));
      }
    }
  }
  Handle(Geom_Curve) c = s->BasisCurve();
  const double a = c->FirstParameter(), z = c->LastParameter();
  if (corners.IsVoid() || Precision::IsInfinite(a) || Precision::IsInfinite(z)) return {};
  for (int i = 0; i <= 64; ++i) profile.Add(c->Value(a + (z - a) * i / 64));
  const gp_Pnt mid = corners.CornerMin().Translated(gp_Vec(corners.CornerMin(), corners.CornerMax()) * 0.5);
  const gp_Pnt from = profile.CornerMin().Translated(gp_Vec(profile.CornerMin(), profile.CornerMax()) * 0.5);
  const double at = gp_Vec(from, mid).Dot(along), room = std::sqrt(corners.SquareExtent()) + std::sqrt(profile.SquareExtent());
  return GeomConvert::SurfaceToBSplineSurface(new Geom_RectangularTrimmedSurface(s, a, z, at - room, at + room));
}

// The faces of a STEP file that lie on an offset OCCT's translator refuses (the offset of a surface written with full
// knots or a crease, as other apps export thin shells): their surface is replaced with the same ordinary B-spline a
// .shapr body gets there. Without it those faces are dropped, and a solid comes in with holes.
void sk_fit_step_offsets(const Handle(StepData_StepModel)& model, double mm_per_unit, double radians_per_unit) {
  if (model.IsNull()) return;
  StepData_Factors units;
  units.InitializeFactors(mm_per_unit, radians_per_unit, 1.0);
  std::map<const Standard_Transient*, Handle(StepGeom_Surface)> fitted;
  const int mode = g_creased_mode;
  g_creased_mode = 0;
  const auto until = std::chrono::steady_clock::now() + std::chrono::seconds(60);
  for (int i = 1; i <= model->NbEntities() && std::chrono::steady_clock::now() < until; ++i) {
    Handle(StepShape_FaceSurface) face = Handle(StepShape_FaceSurface)::DownCast(model->Value(i));
    if (face.IsNull()) continue;
    Handle(StepGeom_OffsetSurface) off = Handle(StepGeom_OffsetSurface)::DownCast(face->FaceGeometry());
    if (off.IsNull()) continue;
    auto at = fitted.find(off.get());
    if (at == fitted.end()) {
      Handle(StepGeom_Surface) instead;
      bool whole = true;  // the fit serves every face on this surface
      try {
        Handle(Geom_Surface) plain;
        try {
          plain = StepToGeom::MakeSurface(off, units);
        } catch (const Standard_Failure&) {
        }
        Handle(Geom_Surface) base = plain.IsNull() ? StepToGeom::MakeSurface(off->BasisSurface(), units) : Handle(Geom_Surface)();
        if (Handle(Geom_SurfaceOfLinearExtrusion) wall = Handle(Geom_SurfaceOfLinearExtrusion)::DownCast(base); !wall.IsNull()) {
          base = within_face(wall, face, mm_per_unit);
          whole = false;
        }
        if (!base.IsNull()) {
          if (Handle(Geom_BSplineSurface) spline = Handle(Geom_BSplineSurface)::DownCast(base); !spline.IsNull()) {
            if (Handle(Geom_BSplineSurface) reduced = without_c0_knots(spline); !reduced.IsNull()) base = reduced;
          }
          Handle(Geom_Surface) fit = approx_offset(base, off->Distance() * mm_per_unit);
          if (!fit.IsNull()) {
            GeomToStep_MakeSurface made(fit, units);
            if (made.IsDone()) instead = made.Value();
          }
        }
      } catch (const Standard_Failure&) {
      }
      if (!whole) {
        if (!instead.IsNull()) face->SetFaceGeometry(instead);
        continue;
      }
      at = fitted.emplace(off.get(), instead).first;
    }
    if (!at->second.IsNull()) face->SetFaceGeometry(at->second);
  }
  g_creased_mode = mode;
  g_creased.clear();
}

// Builds the body with creased offsets as fitted B-splines; when that fails or a face on one runs off its surface,
// with the offsets as themselves; then as before (refused, so the body reports why).
template <typename F>
static TopoDS_Shape build_either(F&& f) {
  struct Restore {
    ~Restore() {
      g_creased_mode = 0;
      g_creased.clear();
    }
  } restore;
  for (int mode = 0; mode < 2; ++mode) {
    g_creased_mode = mode;
    g_creased.clear();
    try {
      TopoDS_Shape s = f();
      if (creased_faces_in_range(s)) return s;
    } catch (Standard_Failure&) {
    } catch (Bad&) {
    }
  }
  g_creased_mode = 2;
  g_creased.clear();
  return f();
}

extern "C" {

int sk_from_brep(const double* data, size_t n, SkShape** out) {
  return guard_b([&] {
    TopoDS_Shape s = build_either([&] {
      Rd r{data, n};
      return build(r);
    });
    if (s.IsNull()) return sk_fail_external("empty body");
    *out = new SkShape{s};
    return 0;
  });
}

// As sk_from_brep, and where each of the stream's `nfaces` faces ended up: its index among the shape's faces (as
// tessellation numbers them), or UINT32_MAX when the repair split, merged or removed it.
int sk_from_brep_faces(const double* data, size_t n, SkShape** out, uint32_t* face_index, size_t nfaces) {
  return guard_b([&] {
    for (size_t i = 0; i < nfaces; ++i) face_index[i] = UINT32_MAX;
    std::vector<TopoDS_Shape> made;
    TopoDS_Shape s = build_either([&] {
      made.clear();
      Rd r{data, n};
      return build(r, &made);
    });
    if (s.IsNull()) return sk_fail_external("empty body");
    TopTools_IndexedMapOfShape map;
    TopExp::MapShapes(s, TopAbs_FACE, map);
    std::vector<bool> claimed(size_t(map.Extent()), false);
    for (size_t i = 0; i < nfaces && i < made.size(); ++i) {
      if (made[i].IsNull() || made[i].ShapeType() != TopAbs_FACE) continue;
      int k = map.FindIndex(made[i]);
      if (k > 0 && !claimed[size_t(k - 1)]) {
        face_index[i] = uint32_t(k - 1);
        claimed[size_t(k - 1)] = true;
      }
    }
    // A face the repair rebuilt (a seam added, new edges, its surface made over) without recording it: the unclaimed
    // face nearest it (centres of their boxes) on the same surface, else the same kind of surface, else any. Nearest first, so two faces sharing one
    // surface (the halves of a cylinder) each find their own.
    auto centre = [](const TopoDS_Shape& f) {
      Bnd_Box b;
      BRepBndLib::Add(f, b, false);
      return b.IsVoid() ? gp_Pnt() : gp_Pnt((b.CornerMin().XYZ() + b.CornerMax().XYZ()) / 2);
    };
    auto surface_of = [](const TopoDS_Shape& f) {
      TopLoc_Location loc;
      return BRep_Tool::Surface(TopoDS::Face(f), loc);
    };
    struct Pair {
      int rank;
      double d;
      size_t i;
      int k;
    };
    std::vector<Pair> pairs;
    for (size_t i = 0; i < nfaces && i < made.size(); ++i) {
      if (face_index[i] != UINT32_MAX || made[i].IsNull() || made[i].ShapeType() != TopAbs_FACE) continue;
      Handle(Geom_Surface) g = surface_of(made[i]);
      if (g.IsNull()) continue;
      gp_Pnt c = centre(made[i]);
      for (int k = 1; k <= map.Extent(); ++k) {
        if (claimed[size_t(k - 1)]) continue;
        Handle(Geom_Surface) h = surface_of(map(k));
        if (h.IsNull()) continue;
        int rank = h == g ? 0 : h->DynamicType() == g->DynamicType() ? 1 : 2;
        pairs.push_back({rank, c.Distance(centre(map(k))), i, k});
      }
    }
    std::sort(pairs.begin(), pairs.end(), [](const Pair& a, const Pair& b) { return a.rank != b.rank ? a.rank < b.rank : a.d < b.d; });
    for (const Pair& p : pairs) {
      if (face_index[p.i] != UINT32_MAX || claimed[size_t(p.k - 1)]) continue;
      face_index[p.i] = uint32_t(p.k - 1);
      claimed[size_t(p.k - 1)] = true;
    }
    *out = new SkShape{s};
    return 0;
  });
}

int sk_to_brep(const SkShape* s, double** out, size_t* n) {
  return guard_b([&] {
    std::vector<double> d = describe(s->shape);
    double* buf = new double[d.size() ? d.size() : 1];
    std::copy(d.begin(), d.end(), buf);
    *out = buf;
    *n = d.size();
    return 0;
  });
}

void sk_doubles_free(double* d) { delete[] d; }

}  // extern "C"
