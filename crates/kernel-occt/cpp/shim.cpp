// C ABI over the bits of OpenCASCADE that ShapeCraft uses.
//
// Every entry point returns 0 on success or 1 on failure (message in sk_last_error()). No C++ exception
// ever leaves this file.

#include "fault.hpp"

#include <cmath>
#include <cstdint>
#include <cstring>
#include <exception>
#include <limits>
#include <map>
#include <sstream>
#include <string>
#include <functional>
#include <tuple>
#include <vector>

#include <BRepAdaptor_Curve.hxx>
#include <BRepTools_WireExplorer.hxx>
#include <TColgp_Array2OfPnt.hxx>
#include <ShapeFix_Face.hxx>
#include <BRepExtrema_DistShapeShape.hxx>
#include <BRepAlgoAPI_Splitter.hxx>
#include <BRepFill.hxx>
#include <BRepOffset_MakeSimpleOffset.hxx>
#include <GeomProjLib.hxx>
#include <GeomLib.hxx>
#include <BRepAlgoAPI_BuilderAlgo.hxx>
#include <GeomLProp_SLProps.hxx>
#include <Geom_BoundedSurface.hxx>
#include <Precision.hxx>
#include <BRepBuilderAPI_MakeVertex.hxx>
#include <ShapeAnalysis_FreeBounds.hxx>
#include <TopTools_HSequenceOfShape.hxx>
#include <BRepOffsetAPI_NormalProjection.hxx>
#include <BRepAlgoAPI_Defeaturing.hxx>
#include <ShapeAnalysis_Surface.hxx>
#include <Geom2dAPI_Interpolate.hxx>
#include <Geom2d_BSplineCurve.hxx>
#include <TColgp_HArray1OfPnt2d.hxx>
#include <ShapeAnalysis_ShapeTolerance.hxx>
#include <ShapeUpgrade_UnifySameDomain.hxx>
#include <BRepTools.hxx>
#include <BinTools.hxx>
#include <Standard_Version.hxx>
#include <cstring>
#include <memory>
#include <BRepOffsetAPI_ThruSections.hxx>
#include <BRepOffsetAPI_MakePipeShell.hxx>
#include <BRepAlgoAPI_Defeaturing.hxx>
#include <optional>
#include <BRepLib_FindSurface.hxx>
#include <BRepAdaptor_CompCurve.hxx>
#include <Geom_Plane.hxx>
#include <BRepOffsetAPI_MakeFilling.hxx>
#include <LocOpe_DPrism.hxx>
#include <BRepOffsetAPI_MakeOffset.hxx>
#include <HLRAlgo_Projector.hxx>
#include <HLRBRep_Algo.hxx>
#include <HLRBRep_HLRToShape.hxx>
#include <BRepOffsetAPI_MakePipe.hxx>
#include <GC_MakeArcOfCircle.hxx>
#include <GeomAPI_Interpolate.hxx>
#include <Geom_BSplineCurve.hxx>
#include <Geom_BSplineSurface.hxx>
#include <TColgp_Array2OfPnt.hxx>
#include <TColStd_HArray1OfReal.hxx>
#include <TColStd_Array1OfInteger.hxx>
#include <TColgp_HArray1OfPnt.hxx>
#include <TColgp_Array1OfPnt.hxx>
#include <TColStd_Array1OfReal.hxx>
#include <TColStd_Array1OfInteger.hxx>
#include <Geom_BSplineCurve.hxx>
#include <gp_Elips.hxx>
#include <gp_Pln.hxx>
#include <gp_Ax3.hxx>
#include <ElSLib.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <BRepTools_ReShape.hxx>
#include <BRepAlgoAPI_Common.hxx>
#include <BRepAlgoAPI_Cut.hxx>
#include <BRepAlgoAPI_Fuse.hxx>
#include <BRepBndLib.hxx>
#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepBuilderAPI_MakePolygon.hxx>
#include <BRepBuilderAPI_MakeWire.hxx>
#include <BRepFilletAPI_MakeFillet.hxx>
#include <BRepFilletAPI_MakeChamfer.hxx>
#include <BRepOffsetAPI_MakeThickSolid.hxx>
#include <BRepOffset_MakeOffset.hxx>
#include <BRepBuilderAPI_GTransform.hxx>
#include <GeomConvert_ApproxSurface.hxx>
#include <GeomConvert_ApproxCurve.hxx>
#include <GeomAdaptor_Surface.hxx>
#include <GeomAdaptor_Curve.hxx>
#include <BRepTools_Modification.hxx>
#include <BRepTools_Modifier.hxx>
#include <GeomConvert.hxx>
#include <Geom_BSplineSurface.hxx>
#include <Geom_BezierSurface.hxx>
#include <Geom_BSplineCurve.hxx>
#include <Geom_BezierCurve.hxx>
#include <Geom_RectangularTrimmedSurface.hxx>
#include <Geom_Conic.hxx>
#include <Geom_SurfaceOfRevolution.hxx>
#include <Geom_TrimmedCurve.hxx>
#include <TColStd_Array1OfInteger.hxx>
#include <algorithm>
#include <BRepBuilderAPI_Sewing.hxx>
#include <BRepBuilderAPI_Copy.hxx>
#include <BRepBuilderAPI_MakeSolid.hxx>
#include <BRepOffsetAPI_MakeOffsetShape.hxx>
#include <BRepLib.hxx>
#include <GeomFill_Trihedron.hxx>
#include <BRepBuilderAPI_MakeWire.hxx>
#include <TColgp_Array1OfVec.hxx>
#include <TColStd_HArray1OfBoolean.hxx>
#include <ShapeFix_Solid.hxx>
#include <ShapeFix_Shape.hxx>
#include <ShapeFix_Wire.hxx>
#include <Message_ProgressIndicator.hxx>
#include <Message_ProgressScope.hxx>
#include <atomic>
#include <memory>
#include <condition_variable>
#include <mutex>
#include <thread>
#include <type_traits>
#include <chrono>
#include <gp_GTrsf.hxx>
#include <gp_Mat.hxx>
#include <gp_Lin.hxx>
#include <BRepClass3d_SolidClassifier.hxx>
#include <BRepPrimAPI_MakeHalfSpace.hxx>
#include <Geom_OffsetSurface.hxx>
#include <BRepAlgoAPI_Section.hxx>
#include <IntCurvesFace_Intersector.hxx>
#include <GeomLib_IsPlanarSurface.hxx>
#include <BRepPrimAPI_MakeRevol.hxx>
#include <TopTools_ListOfShape.hxx>
#include <TopTools_MapOfShape.hxx>
#include <TopTools_DataMapOfShapeShape.hxx>
#include <gp_Ax1.hxx>
#include <gp_Quaternion.hxx>
#include <BRepGProp.hxx>
#include <BRepGProp_Domain.hxx>
#include <BRepGProp_Face.hxx>
#include <BRepGProp_Vinert.hxx>
#include <BRepBuilderAPI_Transform.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <GeomAbs_SurfaceType.hxx>
#include <BRepLib_ToolTriangulatedShape.hxx>
#include <BRepMesh_IncrementalMesh.hxx>
#include <IMeshTools_Parameters.hxx>
#include <BRepPrimAPI_MakeBox.hxx>
#include <BRepPrimAPI_MakePrism.hxx>
#include <BRep_Tool.hxx>
#include <Bnd_Box.hxx>
#include <GCPnts_TangentialDeflection.hxx>
#include <GProp_GProps.hxx>
#include <IFSelect_ReturnStatus.hxx>
#include <Message.hxx>
#include <Message_Messenger.hxx>
#include <Message_PrinterOStream.hxx>
#include <Poly_Triangulation.hxx>
#include <STEPControl_Reader.hxx>
#include <TCollection_AsciiString.hxx>
#include <TColStd_SequenceOfAsciiString.hxx>
#include <STEPCAFControl_Reader.hxx>
#include <STEPCAFControl_Writer.hxx>
#include <XCAFApp_Application.hxx>
#include <XCAFDoc_DocumentTool.hxx>
#include <XCAFDoc_ShapeTool.hxx>
#include <XCAFDoc_ColorTool.hxx>
#include <TDocStd_Document.hxx>
#include <TDataStd_Name.hxx>
#include <TDF_Label.hxx>
#include <TDF_LabelSequence.hxx>
#include <Quantity_Color.hxx>
#include <TCollection_ExtendedString.hxx>
#include <STEPControl_Writer.hxx>
#include <BRepTopAdaptor_FClass2d.hxx>
#include <Geom2d_Curve.hxx>
#include <Geom2d_Line.hxx>
#include <Geom_Surface.hxx>
#include <XSControl_WorkSession.hxx>
#include <DESTEP_Parameters.hxx>
#include <StepData_StepModel.hxx>
#include <IGESControl_Reader.hxx>
#include <IGESControl_Writer.hxx>
#include <BRepBuilderAPI_MakeShapeOnMesh.hxx>
#include <BRepBuilderAPI_Sewing.hxx>
#include <Standard_Failure.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopLoc_Location.hxx>
#include <TopTools_IndexedMapOfShape.hxx>
#include <TopTools_IndexedDataMapOfShapeListOfShape.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Compound.hxx>
#include <BRep_Builder.hxx>
#include <BRep_TVertex.hxx>
#include <TopoDS_Iterator.hxx>
#include <TColgp_Array1OfPnt2d.hxx>
#include <gp_Ax2.hxx>
#include <gp_Circ.hxx>
#include <gp_Pnt.hxx>
#include <gp_Vec.hxx>

struct SkShape {
  TopoDS_Shape shape;
};

struct SkMesh {
  std::vector<float> positions;
  std::vector<float> normals;
  std::vector<uint32_t> indices;
  std::vector<uint32_t> tri_faces;
  std::vector<std::vector<float>> edges;
  std::vector<uint32_t> edge_ids;
  std::vector<uint32_t> edge_faces;  // two face indices per polyline (UINT32_MAX when missing)
};

namespace {

thread_local std::string g_error;

void set_error(const char* msg) { g_error = msg ? msg : "unknown error"; }

int fail(const char* msg) {
  set_error(msg);
  return 1;
}

double volume_of(const TopoDS_Shape& s) {
  GProp_GProps p;
  BRepGProp::VolumeProperties(s, p);
  return p.Mass();
}

// Some operations "succeed" with nonsense (a shell wall thicker than the part). Reject results that aren't
// valid solids or that didn't remove material when they should have.
// `may_grow`: fillets and chamfers on inside corners (where two merged parts meet) add material, so the result
// may be a little larger than before; anything else that grows the body is nonsense.
int put_checked(SkShape** out, const TopoDS_Shape& result, const TopoDS_Shape& before, const char* what,
                bool may_grow = false) {
  if (result.IsNull()) return fail(what);
  BRepCheck_Analyzer check(result);
  if (!check.IsValid()) return fail(what);
  double v = volume_of(result);
  if (!(v > 1e-9) || v > volume_of(before) * (may_grow ? 1.5 : 1.0 + 1e-9)) return fail(what);
  *out = new SkShape{result};
  return 0;
}

// The result of a boolean with the faces that ended up on the same surface merged, so no seams show where parts met.
// Merging can throw on a result that is fine (threads of some sizes, #94): it then stays as cut.
// How far the directions of two planes may differ for `merge_near_coplanar` to join them: under `tol` over the body's
// whole size.
double near_angle(const TopoDS_Shape& shape, double tol) {
  Bnd_Box box;
  BRepBndLib::Add(shape, box);
  if (box.IsVoid()) return 1e-9;
  return std::min(1e-7, std::max(1e-9, tol / (std::sqrt(box.SquareExtent()) + 1.0)));
}

// Whether two planar faces meet along some edge while their planes are a hair apart (parallel to `angle`, under `tol`
// off each other) but not the same to OCCT's own precision: a seam the boolean's own merge leaves where a profile's
// edge was put on a body's edge by way of single-precision display points (4e-7 mm off), or where a wall came from a
// file with rounded directions (#162).
bool near_coplanar_seam(const TopoDS_Shape& shape, double tol, double angle) {
  TopTools_IndexedDataMapOfShapeListOfShape edge_faces;
  TopExp::MapShapesAndAncestors(shape, TopAbs_EDGE, TopAbs_FACE, edge_faces);
  for (int i = 1; i <= edge_faces.Extent(); ++i) {
    const TopTools_ListOfShape& faces = edge_faces(i);
    if (faces.Extent() != 2) continue;
    BRepAdaptor_Surface a(TopoDS::Face(faces.First())), b(TopoDS::Face(faces.Last()));
    if (a.GetType() != GeomAbs_Plane || b.GetType() != GeomAbs_Plane) continue;
    const gp_Pln pa = a.Plane(), pb = b.Plane();
    const gp_Dir da = pa.Axis().Direction(), db = pb.Axis().Direction();
    if (!da.IsParallel(db, angle)) continue;
    const double gap = pa.Distance(pb.Location());
    if (gap < tol && (gap > Precision::Confusion() || !da.IsParallel(db, Precision::Angular()))) return true;
  }
  return false;
}

// `shape` with faces whose planes lie within `tol` of each other merged, when there are such and the merge stays valid.
TopoDS_Shape merge_near_coplanar(const TopoDS_Shape& shape, double tol) {
  try {
    const double angle = near_angle(shape, tol);
    if (!near_coplanar_seam(shape, tol, angle)) return shape;
    ShapeUpgrade_UnifySameDomain unify(shape, Standard_True, Standard_True, Standard_False);
    unify.SetLinearTolerance(tol);
    unify.SetAngularTolerance(angle);
    unify.Build();
    TopoDS_Shape merged = unify.Shape();
    if (merged.IsNull()) return shape;
    // The merged face's edges lie up to `tol` off its plane: their tolerances grow to cover that.
    ShapeFix_Shape fix(merged);
    fix.SetPrecision(tol);
    fix.SetMaxTolerance(tol * 10.0);
    fix.Perform();
    merged = fix.Shape();
    BRepCheck_Analyzer check(merged);
    return check.IsValid() ? merged : shape;
  } catch (const Standard_Failure&) {
    return shape;
  }
}

// The edges of `shape` that lie inside a face with that face on both sides: walked both ways in its wires, or
// INTERNAL. A seam and the open rim of a surface body aren't.
void lone_edges(const TopoDS_Shape& shape, TopTools_IndexedMapOfShape& out) {
  TopTools_IndexedDataMapOfShapeListOfShape faces_of;
  TopExp::MapShapesAndUniqueAncestors(shape, TopAbs_EDGE, TopAbs_FACE, faces_of);
  for (int i = 1; i <= faces_of.Extent(); ++i) {
    if (faces_of(i).Extent() != 1) continue;
    const TopoDS_Edge& edge = TopoDS::Edge(faces_of.FindKey(i));
    const TopoDS_Face& face = TopoDS::Face(faces_of(i).First());
    if (BRep_Tool::IsClosed(edge, face)) continue;
    int uses = 0;
    bool internal = false;
    for (TopExp_Explorer e(face, TopAbs_EDGE); e.More(); e.Next()) {
      if (!e.Current().IsSame(edge)) continue;
      ++uses;
      internal = internal || e.Current().Orientation() == TopAbs_INTERNAL;
    }
    if (internal || uses >= 2) out.Add(edge);
  }
}

// `shape` without its lone edges other than those in `keep` (an edge of the tool lying in a face is cut into it and
// left there), when there are such and the result stays valid.
TopoDS_Shape drop_lone_edges(const TopoDS_Shape& shape, const TopTools_MapOfShape& keep) {
  try {
    TopTools_IndexedMapOfShape lone;
    lone_edges(shape, lone);
    BRepTools_ReShape reshape;
    bool any = false;
    for (int i = 1; i <= lone.Extent(); ++i) {
      if (keep.Contains(lone(i))) continue;
      reshape.Remove(lone(i));
      any = true;
    }
    if (!any) return shape;
    TopoDS_Shape cleaned = reshape.Apply(shape);
    if (cleaned.IsNull()) return shape;
    ShapeFix_Shape fix(cleaned);
    fix.Perform();
    cleaned = fix.Shape();
    BRepCheck_Analyzer check(cleaned);
    return check.IsValid() ? cleaned : shape;
  } catch (const Standard_Failure&) {
    return shape;
  }
}

template <class Op>
TopoDS_Shape merged_result(Op& op) {
  const TopoDS_Shape plain = op.Shape();
  try {
    op.SimplifyResult();
  } catch (const Standard_Failure&) {
    return plain;
  }
  const TopoDS_Shape merged = merge_near_coplanar(op.Shape(), 1e-5);
  // Lines that already lay loose in a face (Project as Edge) stay, with the pieces this boolean cut them into.
  TopTools_MapOfShape keep;
  try {
    for (const TopTools_ListOfShape* inputs : {&op.Arguments(), &op.Tools()}) {
      for (TopTools_ListIteratorOfListOfShape in(*inputs); in.More(); in.Next()) {
        TopTools_IndexedMapOfShape lone;
        lone_edges(in.Value(), lone);
        for (int i = 1; i <= lone.Extent(); ++i) {
          keep.Add(lone(i));
          for (TopTools_ListIteratorOfListOfShape m(op.Modified(lone(i))); m.More(); m.Next()) keep.Add(m.Value());
        }
      }
    }
  } catch (const Standard_Failure&) {
    return merged;
  }
  return drop_lone_edges(merged, keep);
}

// Two straight-walled free-form faces that run on into each other over a straight edge, as a thread's walls do once a
// turn: nothing to see there, like a seam. Both surfaces end there, so a line drawn on one wall isn't taken for this.
bool runs_on(const TopoDS_Edge& edge, const TopTools_ListOfShape& faces) {
  if (faces.Extent() != 2) return false;
  struct Side {
    Handle(Geom_Surface) surface;
    Handle(Geom2d_Curve) curve;
    double from = 0.0, to = 0.0;
  } side[2];
  int k = 0;
  for (TopTools_ListIteratorOfListOfShape it(faces); it.More(); it.Next(), ++k) {
    const TopoDS_Face& f = TopoDS::Face(it.Value());
    Side& d = side[k];
    // Moved bodies' faces carry their place in a location: this gives the surface where it is.
    d.surface = BRep_Tool::Surface(f);
    Handle(Geom_BSplineSurface) b = Handle(Geom_BSplineSurface)::DownCast(d.surface);
    if (b.IsNull() || (b->UDegree() != 1 && b->VDegree() != 1)) return false;
    d.curve = BRep_Tool::CurveOnSurface(edge, f, d.from, d.to);
    if (d.curve.IsNull()) return false;
  }
  BRepAdaptor_Curve line(edge);
  const gp_Pnt first = line.Value(line.FirstParameter()), last = line.Value(line.LastParameter());
  const double length = first.Distance(last);
  if (length < 1e-9) return false;
  const gp_Pnt mid = line.Value((line.FirstParameter() + line.LastParameter()) / 2.0);
  if (gp_Lin(first, gp_Dir(gp_Vec(first, last))).Distance(mid) > length * 1e-3) return false;
  const gp_Vec along = gp_Vec(first, last) / length;
  for (double t : {0.1, 0.5, 0.9}) {
    gp_Vec normal[2];
    double bend[2];
    for (int n = 0; n < 2; ++n) {
      const gp_Pnt2d uv = side[n].curve->Value(side[n].from + (side[n].to - side[n].from) * t);
      const Handle(Geom_BSplineSurface) b = Handle(Geom_BSplineSurface)::DownCast(side[n].surface);
      double u0, u1, v0, v1;
      b->Bounds(u0, u1, v0, v1);
      // Along the walls: the direction that isn't straight.
      const bool by_u = b->VDegree() == 1;
      const double here = by_u ? uv.X() : uv.Y(), low = by_u ? u0 : v0, high = by_u ? u1 : v1;
      if (std::min(std::abs(here - low), std::abs(here - high)) > (high - low) * 1e-5) return false;
      gp_Pnt p;
      gp_Vec u, v, uu, vv, w;
      side[n].surface->D2(uv.X(), uv.Y(), p, u, v, uu, vv, w);
      normal[n] = u.Crossed(v);
      const double size = normal[n].Magnitude();
      if (size < 1e-12) return false;
      normal[n] /= size;
      // Which way is across the edge, and how the surface bends that way.
      const gp_Vec across = normal[n].Crossed(along);
      const double e = u * u, f = u * v, g = v * v, det = e * g - f * f;
      const double du = (g * (across * u) - f * (across * v)) / det, dv = (e * (across * v) - f * (across * u)) / det;
      bend[n] = (uu * normal[n]) * du * du + 2.0 * (w * normal[n]) * du * dv + (vv * normal[n]) * dv * dv;
    }
    const double dot = normal[0] * normal[1];
    if (std::abs(dot) < 1.0 - 1e-6) return false;
    if (dot < 0.0) bend[1] = -bend[1];
    if (std::abs(bend[0] - bend[1]) > 0.05 * std::max(std::abs(bend[0]), std::abs(bend[1])) + 1e-6) return false;
  }
  return true;
}

int put(SkShape** out, const TopoDS_Shape& s) {
  if (s.IsNull()) return fail("operation produced an empty shape");
  *out = new SkShape{s};
  return 0;
}

// OCCT logs to stdout by default; the CLI and MCP server use stdout for their own output.
void quiet_messenger() {
  static const bool done = [] {
    Message::DefaultMessenger()->RemovePrinters(STANDARD_TYPE(Message_PrinterOStream));
    return true;
  }();
  (void)done;
}

// Stopping long OCCT work (#21, #22). An import running on its own thread marks itself cancellable; Cancel then sets
// g_cancel. A deadline (per thread) bounds one step, such as repairing one shape. Only the calls that take a
// progress range look at these, between their own pieces of work.
std::atomic<bool> g_cancel{false};
thread_local bool g_cancellable = false;
thread_local double g_deadline = 0.0;

template <typename F>
int catching(F& f) {
  try {
    quiet_messenger();
    return f();
  } catch (const Standard_Failure& e) {
    return fail(e.GetMessageString());
  } catch (const std::exception& e) {
    return fail(e.what());
  } catch (...) {
    return fail(kFailed);  // on Windows a memory fault ends up here too
  }
}

// Every entry point that runs OCCT goes through here: no exception leaves, and a bad read inside OCCT fails the
// operation instead of ending the app (fault.cpp).
template <typename F>
int guard(F&& f) {
  const double deadline = g_deadline;
  int faulted = 0;
  const int code = sk_protect([](void* p) { return catching(*static_cast<std::remove_reference_t<F>*>(p)); }, &f, &faulted);
  if (!faulted) return code;
  g_deadline = deadline;
  return fail(kFailed);
}

double now_s() { return std::chrono::duration<double>(std::chrono::steady_clock::now().time_since_epoch()).count(); }

bool stop_now() { return (g_cancellable && g_cancel.load()) || (g_deadline > 0.0 && now_s() > g_deadline); }

TopoDS_Shape meshed_copy(const TopoDS_Shape& shape, double deflection, double angle);

class SkProgress : public Message_ProgressIndicator {
 public:
  Standard_Boolean UserBreak() override { return stop_now(); }
  void Show(const Message_ProgressScope&, const Standard_Boolean) override {}
};

// Runs `f` with a deadline `seconds` from now (none when 0), restoring the one before.
template <typename F>
auto with_deadline(double seconds, F&& f) {
  struct Restore {
    double before;
    ~Restore() { g_deadline = before; }
  } restore{g_deadline};
  if (seconds > 0.0) g_deadline = now_s() + seconds;
  return f();
}

}  // namespace

// For the other translation units (brep.cpp).
int sk_fail_external(const char* msg) { return fail(msg); }
void sk_quiet_external() { quiet_messenger(); }

extern "C" {

const char* sk_last_error() { return g_error.c_str(); }

// This thread's long OCCT work may be stopped by sk_cancel (an import on its own thread).
void sk_cancellable(int on) { g_cancellable = on != 0; }

// Gives this thread's long OCCT work (offsets) a time limit of `seconds` from now; 0 takes it away.
void sk_time_limit(double seconds) { g_deadline = seconds > 0.0 ? now_s() + seconds : 0.0; }

// Asks cancellable work to stop at its next check (1), or clears that (0) before the next import.
void sk_cancel(int on) { g_cancel.store(on != 0); }

void sk_shape_free(SkShape* s) { delete s; }

int sk_make_box(double x, double y, double z, double dx, double dy, double dz, SkShape** out) {
  return guard([&] {
    BRepPrimAPI_MakeBox mk(gp_Pnt(x, y, z), dx, dy, dz);
    mk.Build();
    if (!mk.IsDone()) return fail("box failed");
    return put(out, mk.Shape());
  });
}

int sk_extrude_polygon(const double* xyz, size_t n, double dx, double dy, double dz, SkShape** out) {
  return guard([&] {
    if (n < 3) return fail("a polygon needs at least 3 points");
    BRepBuilderAPI_MakePolygon poly;
    for (size_t i = 0; i < n; ++i) poly.Add(gp_Pnt(xyz[3 * i], xyz[3 * i + 1], xyz[3 * i + 2]));
    poly.Close();
    if (!poly.IsDone()) return fail("polygon is degenerate");
    BRepBuilderAPI_MakeFace face(poly.Wire(), Standard_True);
    if (!face.IsDone()) return fail("polygon is not planar");
    BRepPrimAPI_MakePrism prism(face.Face(), gp_Vec(dx, dy, dz));
    prism.Build();
    if (!prism.IsDone()) return fail("extrude failed");
    return put(out, prism.Shape());
  });
}

int sk_extrude_circle(double cx, double cy, double cz, double r, double dx, double dy, double dz, SkShape** out) {
  return guard([&] {
    gp_Vec v(dx, dy, dz);
    if (v.Magnitude() <= 0.0) return fail("zero extrude direction");
    gp_Circ circ(gp_Ax2(gp_Pnt(cx, cy, cz), gp_Dir(v)), r);
    TopoDS_Edge edge = BRepBuilderAPI_MakeEdge(circ);
    TopoDS_Wire wire = BRepBuilderAPI_MakeWire(edge);
    BRepBuilderAPI_MakeFace face(wire, Standard_True);
    if (!face.IsDone()) return fail("circle face failed");
    BRepPrimAPI_MakePrism prism(face.Face(), v);
    prism.Build();
    if (!prism.IsDone()) return fail("extrude failed");
    return put(out, prism.Shape());
  });
}

// op: 0 union, 1 subtract, 2 intersect
int sk_boolean(int op, const SkShape* a, const SkShape* b, SkShape** out) {
  return guard([&] {
    TopoDS_Shape r;
    bool ok = false;
    if (op == 0) {
      BRepAlgoAPI_Fuse f(a->shape, b->shape);
      ok = f.IsDone() && !f.HasErrors();
      if (ok) {
        r = merged_result(f);
      }
    } else if (op == 1) {
      BRepAlgoAPI_Cut c(a->shape, b->shape);
      ok = c.IsDone() && !c.HasErrors();
      if (ok) {
        r = merged_result(c);
      }
    } else if (op == 2) {
      BRepAlgoAPI_Common c(a->shape, b->shape);
      ok = c.IsDone() && !c.HasErrors();
      if (ok) {
        r = merged_result(c);
      }
    } else {
      return fail("unknown boolean op");
    }
    if (!ok) return fail("boolean failed");
    return put(out, r);
  });
}

// Joins (op 0) or cuts (op 1) `a` with `n` tools in one operation: one round of intersecting, one of merging faces,
// instead of one of each per tool on an ever bigger body. Bodies whose boxes meet no other's take no part: in a union
// they are in the result as they are, in a cut they change nothing (#162).
int sk_boolean_many(int op, const SkShape* a, const SkShape* const* tools, size_t n, SkShape** out) {
  return guard([&] {
    if (op != 0 && op != 1) return fail("unknown boolean op");
    std::vector<TopoDS_Shape> parts{a->shape};
    for (size_t i = 0; i < n; ++i) parts.push_back(tools[i]->shape);
    std::vector<Bnd_Box> boxes(parts.size());
    for (size_t i = 0; i < parts.size(); ++i) {
      // Not the tight boxes (slow on free-form faces): these reach a little further, never less.
      BRepBndLib::Add(parts[i], boxes[i], Standard_False);
      boxes[i].Enlarge(1e-4);
    }
    // Groups of bodies whose boxes meet, directly or by way of others. In a cut only the target's neighbours count.
    std::vector<size_t> group(parts.size());
    for (size_t i = 0; i < parts.size(); ++i) group[i] = i;
    std::function<size_t(size_t)> root = [&](size_t i) { return group[i] == i ? i : group[i] = root(group[i]); };
    for (size_t i = 0; i < (op == 0 ? parts.size() : 1); ++i)
      for (size_t j = i + 1; j < parts.size(); ++j)
        if (!boxes[i].IsOut(boxes[j])) group[std::max(root(i), root(j))] = std::min(root(i), root(j));
    TopoDS_Compound all;
    BRep_Builder bb;
    bb.MakeCompound(all);
    size_t made = 0;
    TopoDS_Shape only;
    for (size_t g = 0; g < (op == 0 ? parts.size() : 1); ++g) {
      if (root(g) != g) continue;
      TopTools_ListOfShape first, rest;
      first.Append(parts[g]);
      for (size_t i = g + 1; i < parts.size(); ++i)
        if (root(i) == g) rest.Append(parts[i]);
      TopoDS_Shape r = parts[g];
      if (!rest.IsEmpty()) {
        auto run = [&](auto&& what) {
          what.SetArguments(first);
          what.SetTools(rest);
          what.SetRunParallel(Standard_True);
          what.Build();
          return what.IsDone() && !what.HasErrors() ? merged_result(what) : TopoDS_Shape();
        };
        r = op == 0 ? run(BRepAlgoAPI_Fuse()) : run(BRepAlgoAPI_Cut());
        if (r.IsNull()) return fail("boolean failed");
        BRepCheck_Analyzer check(r);
        if (!check.IsValid()) return fail("boolean failed");
      }
      if (stop_now()) return fail(g_cancel.load() ? "canceled" : "stopped: it took longer than its time limit");
      bb.Add(all, r);
      only = r;
      ++made;
    }
    return put(out, made == 1 ? only : TopoDS_Shape(all));
  });
}

// Whether `b` has exactly the faces of `a`: the very same ones, not copies.
int sk_same_faces(const SkShape* a, const SkShape* b, int* same) {
  return guard([&] {
    TopTools_IndexedMapOfShape fa, fb;
    TopExp::MapShapes(a->shape, TopAbs_FACE, fa);
    TopExp::MapShapes(b->shape, TopAbs_FACE, fb);
    *same = fa.Extent() == fb.Extent();
    for (int i = 1; *same && i <= fb.Extent(); ++i) *same = fa.Contains(fb(i));
    return 0;
  });
}

int sk_fillet_all_edges(const SkShape* s, double radius, SkShape** out) {
  return guard([&] {
    BRepFilletAPI_MakeFillet mk(s->shape);
    TopTools_IndexedMapOfShape edges;
    TopExp::MapShapes(s->shape, TopAbs_EDGE, edges);
    for (int i = 1; i <= edges.Extent(); ++i) mk.Add(radius, TopoDS::Edge(edges(i)));
    mk.Build();
    if (!mk.IsDone()) return fail("fillet failed (radius too large?)");
    return put_checked(out, mk.Shape(), s->shape, "fillet failed (radius too large?)", true);
  });
}

namespace {

// Whether a shape's B-spline surfaces are so dense (knot spans times the points each span takes) that integrating
// them exactly could run for minutes. The densest body of a large real-project corpus scores about 50,000; this is
// eight times that, so ordinary bodies keep their exact values.
bool dense_bsplines(const TopoDS_Shape& shape) {
  const long long limit = 400000;
  long long work = 0;
  for (TopExp_Explorer fx(shape, TopAbs_FACE); fx.More(); fx.Next()) {
    Handle(Geom_Surface) g = BRep_Tool::Surface(TopoDS::Face(fx.Current()));
    while (!g.IsNull() && g->IsKind(STANDARD_TYPE(Geom_RectangularTrimmedSurface)))
      g = Handle(Geom_RectangularTrimmedSurface)::DownCast(g)->BasisSurface();
    Handle(Geom_BSplineSurface) b = Handle(Geom_BSplineSurface)::DownCast(g);
    if (b.IsNull()) continue;
    work += (long long)(b->NbUKnots() - 1) * (b->NbVKnots() - 1) * (b->UDegree() + 1) * (b->VDegree() + 1);
    if (work > limit) return true;
  }
  return false;
}

// Whether a face is a round one (cylinder, cone, sphere, torus) bounded by free-form curves (a wrapped profile's hole).
bool round_with_free_edges(const TopoDS_Face& f) {
  const GeomAbs_SurfaceType st = BRepAdaptor_Surface(f, Standard_False).GetType();
  if (st != GeomAbs_Cylinder && st != GeomAbs_Cone && st != GeomAbs_Sphere && st != GeomAbs_Torus) return false;
  for (TopExp_Explorer ex(f, TopAbs_EDGE); ex.More(); ex.Next()) {
    const GeomAbs_CurveType c = BRepAdaptor_Curve(TopoDS::Edge(ex.Current())).GetType();
    if (c == GeomAbs_BSplineCurve || c == GeomAbs_BezierCurve || c == GeomAbs_OtherCurve) return true;
  }
  return false;
}

// How much there is to integrate on a body's free-form faces: the pieces of each surface and of the curves round it.
long integration_work(const TopoDS_Shape& shape) {
  long work = 0;
  for (TopExp_Explorer fx(shape, TopAbs_FACE); fx.More(); fx.Next()) {
    const TopoDS_Face& f = TopoDS::Face(fx.Current());
    TopLoc_Location loc;
    if (BRep_Tool::Surface(f, loc).IsNull()) continue;
    BRepAdaptor_Surface s(f, Standard_False);
    const long pieces = s.GetType() == GeomAbs_BSplineSurface ? long(s.NbUKnots() - 1) + long(s.NbVKnots() - 1) : 1;
    for (TopExp_Explorer ex(f, TopAbs_EDGE); ex.More(); ex.Next()) {
      BRepAdaptor_Curve c(TopoDS::Edge(ex.Current()));
      work += pieces * (c.GetType() == GeomAbs_BSplineCurve ? c.NbKnots() - 1 : 1);
    }
  }
  return work;
}

// Volume and surface properties from the geometry itself. The fixed Gauss rule is exact on faces bounded by lines and
// conics, but percents off on round ones bounded by free-form curves: a body with such a face is integrated adaptively.
// Everything else keeps the fixed rule (the adaptive one is slow on big imports, and unstable on free-form surfaces such
// as a G2 round); so do the other faces of a body too big to be done in time otherwise.
void exact_props(const TopoDS_Shape& shape, GProp_GProps& vol, GProp_GProps& surf) {
  // 1e-4 relative: the wrapped faces converge to the same volume from 1e-3 down; tighter only costs time.
  constexpr double kRelative = 1e-4;
  constexpr long kWork = 80000;  // a second's worth or less
  bool any = false;
  for (TopExp_Explorer fx(shape, TopAbs_FACE); fx.More() && !any; fx.Next()) any = round_with_free_edges(TopoDS::Face(fx.Current()));
  if (!any) {
    BRepGProp::VolumeProperties(shape, vol);
    BRepGProp::SurfaceProperties(shape, surf);
    return;
  }
  if (integration_work(shape) <= kWork) {
    BRepGProp::VolumeProperties(shape, vol, kRelative);
    BRepGProp::SurfaceProperties(shape, surf, kRelative);
    return;
  }
  // Volumes of single faces add up when they are measured from one point.
  gp_XYZ middle(0, 0, 0);
  int corners = 0;
  for (TopExp_Explorer vx(shape, TopAbs_VERTEX); vx.More(); vx.Next(), ++corners) middle += BRep_Tool::Pnt(TopoDS::Vertex(vx.Current())).XYZ();
  const gp_Pnt at(corners > 0 ? middle / corners : middle);
  for (TopExp_Explorer fx(shape, TopAbs_FACE); fx.More(); fx.Next()) {
    const TopoDS_Face& f = TopoDS::Face(fx.Current());
    TopLoc_Location loc;
    if (BRep_Tool::Surface(f, loc).IsNull()) continue;
    const bool adaptive = round_with_free_edges(f);
    GProp_GProps skin;
    if (adaptive) BRepGProp::SurfaceProperties(f, skin, kRelative);
    else BRepGProp::SurfaceProperties(f, skin);
    surf.Add(skin);
    if (f.Orientation() != TopAbs_FORWARD && f.Orientation() != TopAbs_REVERSED) continue;
    BRepGProp_Face face;
    face.Load(f);
    BRepGProp_Vinert part;
    part.SetLocation(at);
    if (f.NbChildren() == 0) {
      if (adaptive) part.Perform(face, kRelative);
      else part.Perform(face);
    } else {
      BRepGProp_Domain domain(f);
      if (adaptive) part.Perform(face, domain, kRelative);
      else part.Perform(face, domain);
    }
    vol.Add(part);
  }
}

}  // namespace

int sk_is_valid(const SkShape* s, int* valid) {
  return guard([&] {
    *valid = BRepCheck_Analyzer(s->shape).IsValid();
    return 0;
  });
}

// `mode` 0: exact, or from the triangles for very dense free-form bodies; 1: always from the triangles. `meshed` says
// which it was.
int sk_mass_props(const SkShape* s, int mode, double* volume, double* area, double* centroid, int* meshed) {
  return guard([&] {
    GProp_GProps vol, surf;
    const bool dense = dense_bsplines(s->shape);
    *meshed = mode == 1 || dense;
    if (*meshed) {
      // Integrating dense free-form surfaces exactly can take OCCT practically forever (#20): such a body's
      // properties come from its triangles (its own when it is nothing but triangles, else made here at 0.1% of its
      // size: volumes come within 0.1% typically, and it takes a second where exact takes minutes).
      TopoDS_Shape of = s->shape;
      bool has_mesh = true;
      for (TopExp_Explorer fx(s->shape, TopAbs_FACE); fx.More() && has_mesh; fx.Next()) {
        TopLoc_Location loc;
        has_mesh = !BRep_Tool::Triangulation(TopoDS::Face(fx.Current()), loc).IsNull();
      }
      if (!has_mesh) {
        Bnd_Box box;
        BRepBndLib::Add(s->shape, box);
        double size = box.IsVoid() ? 0.0 : std::sqrt(box.SquareExtent());
        // Dense surfaces twice as coarse: they can take the mesher past its time otherwise.
        of = dense ? meshed_copy(s->shape, std::max(0.02, size * 2e-3), 0.35) : meshed_copy(s->shape, size > 0 ? size * 1e-3 : 0.02, 0.2);
      }
      BRepGProp::VolumeProperties(of, vol, Standard_False, Standard_False, Standard_True);
      BRepGProp::SurfaceProperties(of, surf, Standard_False, Standard_True);
    } else {
      exact_props(s->shape, vol, surf);
    }
    *volume = vol.Mass();
    *area = surf.Mass();
    // A face or shell has no volume: its middle is the surface's centre of mass.
    gp_Pnt c = std::abs(vol.Mass()) > 1e-12 ? vol.CentreOfMass() : surf.CentreOfMass();
    centroid[0] = c.X();
    centroid[1] = c.Y();
    centroid[2] = c.Z();
    return 0;
  });
}

// An independent copy of the shape's geometry, for work on another thread that may outlive this one's use of it.
int sk_copy(const SkShape* s, SkShape** out) {
  return guard([&] {
    BRepBuilderAPI_Copy copy(s->shape, Standard_True, Standard_False);
    return put(out, copy.Shape());
  });
}

// Quick bounds from the shape's triangles where it has them (the geometry's own box elsewhere): for shapes whose
// exact bounds take too long.
int sk_bounds_mesh(const SkShape* s, double* min, double* max) {
  return guard([&] {
    Bnd_Box box;
    BRepBndLib::Add(s->shape, box, Standard_True);
    if (box.IsVoid()) return fail("shape has no extent");
    box.SetGap(0.0);
    box.Get(min[0], min[1], min[2], max[0], max[1], max[2]);
    return 0;
  });
}

int sk_bounds(const SkShape* s, double* min, double* max) {
  return guard([&] {
    // Tight bounds from the geometry itself, not padded by tolerances.
    Bnd_Box box;
    BRepBndLib::AddOptimal(s->shape, box, Standard_False, Standard_False);
    if (box.IsVoid()) return fail("shape has no extent");
    box.Get(min[0], min[1], min[2], max[0], max[1], max[2]);
    return 0;
  });
}

}  // extern "C"

namespace {
// Meshes the shape at `deflection`. OCCT's mesher can take minutes on some free-form faces, most of it on going back
// over the inside of each for triangles that stray, and can't be stopped inside one. So that (`check`) is left for
// bodies a first mesh without it shows to be light; on heavy ones the triangles are small as they are. A try that
// runs past its time stops between faces, and the next starts over, coarser and turning further from point to point:
// the faces it was at have half a mesh, and nothing says which they are. The last try has no limit.
void mesh_in_time(const TopoDS_Shape& shape, double deflection, double angle) {
  auto mesh = [&](double coarser, double turn, double seconds, bool check) {
    IMeshTools_Parameters params;
    params.Deflection = deflection * coarser;
    params.Angle = std::min(angle * turn, std::max(angle, 0.7));
    params.Relative = Standard_False;
    params.InParallel = Standard_True;
    params.ControlSurfaceDeflection = check;
    if (seconds <= 0.0) {
      BRepMesh_IncrementalMesh(shape, params);
      return true;
    }
    Handle(SkProgress) progress = new SkProgress();
    const bool stopped = with_deadline(seconds, [&] {
      BRepMesh_IncrementalMesh m(shape, params, progress->Start());
      return stop_now();
    });
    if (stopped) BRepTools::Clean(shape);
    return !stopped;
  };
  constexpr double kSeconds = 10.0, kDenseSeconds = 45.0, kLightSeconds = 1.5;
  constexpr long kLightTriangles = 25000;  // in one face
  const double started = now_s();
  if (dense_bsplines(shape)) {
    // One dense surface can take all of the tries below, each to its end: straight to what its volume is measured on.
    Bnd_Box box;
    BRepBndLib::Add(shape, box);
    const double size = box.IsVoid() ? 0.0 : std::sqrt(box.SquareExtent());
    if (!mesh(std::max(1.0, size * 2e-3 / deflection), 1.75, kDenseSeconds, false)) mesh(64.0, 3.5, 0.0, false);
    return;
  }
  if (mesh(1.0, 1.0, kSeconds, false)) {
    const double took = now_s() - started;
    long most = 0;
    bool curved = false;
    for (TopExp_Explorer ex(shape, TopAbs_FACE); ex.More(); ex.Next()) {
      const TopoDS_Face& f = TopoDS::Face(ex.Current());
      TopLoc_Location loc;
      Handle(Poly_Triangulation) tri = BRep_Tool::Triangulation(f, loc);
      if (!tri.IsNull()) most = std::max(most, long(tri->NbTriangles()));
      // Only these are gone back over.
      const GeomAbs_SurfaceType kind = BRepAdaptor_Surface(f, Standard_False).GetType();
      curved = curved || kind >= GeomAbs_BezierSurface;
    }
    if (!curved || took > kLightSeconds || most > kLightTriangles) return;
    BRepTools::Clean(shape);
    if (mesh(1.0, 1.0, kSeconds, true) || mesh(1.0, 1.0, kSeconds, false)) return;
  }
  if (!mesh(4.0, 2.0, kSeconds, false)) mesh(64.0, 3.5, 0.0, false);
}

// Display meshing may not run on for good: OCCT's mesher can, on a face it can't settle, and nothing stops it inside
// one face. The mesh is made on a copy, on its own thread; past kMeshWatchSeconds that thread is left to finish on
// its own (its copy keeps what it needs alive) and the body fails with a reason instead of holding up the import.
constexpr double kMeshWatchSeconds = 120.0;

bool meshed_at(const TopoDS_Shape& shape, double deflection) {
  bool any = false;
  for (TopExp_Explorer ex(shape, TopAbs_FACE); ex.More(); ex.Next()) {
    TopLoc_Location loc;
    Handle(Poly_Triangulation) tri = BRep_Tool::Triangulation(TopoDS::Face(ex.Current()), loc);
    if (tri.IsNull() || tri->Deflection() > deflection * 1.0001) return false;
    any = true;
  }
  return any;
}

// The shape meshed, on a copy that shares its geometry: the triangles are taken from there and go with it. Left on the
// shape itself they'd stay for as long as the body does, a second and larger copy of every mesh on screen.
TopoDS_Shape meshed_copy(const TopoDS_Shape& shape, double deflection, double angle) {
  struct Job {
    TopoDS_Shape copy;
    std::mutex m;
    std::condition_variable cv;
    bool done = false;
    int code = 0;
  };
  auto job = std::make_shared<Job>();
  job->copy = BRepBuilderAPI_Copy(shape, Standard_False, Standard_False).Shape();
  std::thread([job, deflection, angle] {
    const int code = guard([&] {
      mesh_in_time(job->copy, deflection, angle);
      return 0;
    });
    std::lock_guard<std::mutex> lock(job->m);
    job->code = code;
    job->done = true;
    job->cv.notify_all();
  }).detach();
  std::unique_lock<std::mutex> lock(job->m);
  if (!job->cv.wait_for(lock, std::chrono::duration<double>(kMeshWatchSeconds), [&] { return job->done; })) {
    throw Standard_Failure("meshing this body ran past two minutes");
  }
  if (job->code != 0) throw Standard_Failure("meshing this body failed");
  return job->copy;
}

}  // namespace

// From brep.cpp.
bool sk_has_step_offsets(const Handle(StepData_StepModel)& model);
void sk_fit_step_offsets(const Handle(StepData_StepModel)& model, double mm_per_unit, double radians_per_unit);
bool sk_has_step_crossed_turns(const Handle(StepData_StepModel)& model);
void sk_cut_step_crossed_turns(const Handle(StepData_StepModel)& model, double mm_per_unit, double radians_per_unit);

// Reads the file and makes its surfaces ones OCCT can translate.
static bool read_step_file(STEPControl_Reader& reader, const char* path) {
  if (reader.ReadFile(path) != IFSelect_RetDone) return false;
  const bool offsets = sk_has_step_offsets(reader.StepModel()), turns = sk_has_step_crossed_turns(reader.StepModel());
  if (!offsets && !turns) return true;
  TColStd_SequenceOfAsciiString lengths, angles, solid;
  reader.FileUnits(lengths, angles, solid);
  auto is = [](const TColStd_SequenceOfAsciiString& names, const char* name) {
    if (names.IsEmpty()) return false;
    TCollection_AsciiString n = names.First();
    n.LowerCase();
    return n.IsEqual(name);
  };
  const double mm = is(lengths, "metre") ? 1000.0 : is(lengths, "centimetre") ? 10.0 : is(lengths, "inch") ? 25.4 : is(lengths, "foot") ? 304.8 : 1.0;
  const double radians = is(angles, "degree") ? std::acos(-1.0) / 180.0 : 1.0;
  if (turns) sk_cut_step_crossed_turns(reader.StepModel(), mm, radians);
  if (offsets) sk_fit_step_offsets(reader.StepModel(), mm, radians);
  return true;
}

static bool free_form(const Handle(Geom_Surface)& s) {
  return s->IsKind(STANDARD_TYPE(Geom_BSplineSurface)) || s->IsKind(STANDARD_TYPE(Geom_OffsetSurface));
}

// OCCT's repair of a file's faces can set the two rims of a band a whole turn or two apart on its surface and bridge them
// with edges of no length, where the surface is no point at all: the face then goes round twice, and its area and the
// body's volume are off. Such a band gets its rims back on one turn.
static void unwind_band(const TopoDS_Face& whole) {
  const TopoDS_Face f = TopoDS::Face(whole.Oriented(TopAbs_FORWARD));
  TopLoc_Location loc;
  Handle(Geom_Surface) s = BRep_Tool::Surface(f, loc);
  if (s.IsNull() || !s->IsUPeriodic()) return;
  const double turn = s->UPeriod();
  struct Piece {
    TopoDS_Edge edge;
    Handle(Geom2d_Curve) on;
    double first, last, shift;
  };
  std::vector<std::pair<TopoDS_Wire, std::vector<Piece>>> unwound;
  for (TopoDS_Iterator w(f); w.More(); w.Next()) {
    if (w.Value().ShapeType() != TopAbs_WIRE) continue;
    std::vector<Piece> pieces;
    bool bridged = false;
    for (TopoDS_Iterator e(w.Value().Oriented(TopAbs_FORWARD)); e.More(); e.Next()) {
      Piece p{TopoDS::Edge(e.Value()), {}, 0, 0, 0};
      p.on = BRep_Tool::CurveOnSurface(p.edge, f, p.first, p.last);
      if (p.on.IsNull()) return;
      if (BRep_Tool::Degenerated(p.edge)) {
        const gp_Pnt2d a = p.on->Value(p.first);
        if (s->Value(a.X(), a.Y()).Distance(s->Value(a.X() + turn / 2, a.Y())) > 1e-4) {
          bridged = true;
          continue;
        }
      }
      pieces.push_back(p);
    }
    if (!bridged) continue;
    if (pieces.size() < 2) return;
    // End to end, each piece starts where the one before it stopped, whole turns apart at most.
    auto ends = [](const Piece& p) {
      gp_Pnt2d a = p.on->Value(p.first), b = p.on->Value(p.last);
      if (p.edge.Orientation() == TopAbs_REVERSED) std::swap(a, b);
      return std::make_pair(a, b);
    };
    const double slack = 1e-3 * turn;
    for (size_t i = 1; i <= pieces.size(); ++i) {
      const Piece& before = pieces[i - 1];
      const gp_Pnt2d from = ends(before).second;
      const gp_Pnt2d to = ends(pieces[i % pieces.size()]).first;
      const double gap = from.X() + before.shift - to.X(), turns = std::round(gap / turn) * turn;
      if (std::fabs(gap - turns) > slack || std::fabs(from.Y() - to.Y()) > 1e-3 * std::max(1.0, std::fabs(from.Y()))) return;
      if (i < pieces.size()) pieces[i].shift = turns;
      else if (std::fabs(turns - pieces[0].shift) > slack) return;
    }
    double low = 1e300;
    for (const Piece& p : pieces) low = std::min({low, ends(p).first.X() + p.shift, ends(p).second.X() + p.shift});
    const double home = std::floor(low / turn + 1e-6) * turn;
    for (Piece& p : pieces) p.shift -= home;
    unwound.push_back({TopoDS::Wire(w.Value()), pieces});
  }
  BRep_Builder bb;
  for (auto& [old, pieces] : unwound) {
    TopoDS_Wire wire;
    bb.MakeWire(wire);
    for (size_t i = 0; i < pieces.size(); ++i) {
      const Piece& p = pieces[i];
      auto moved = [](const Piece& q) { return Handle(Geom2d_Curve)::DownCast(q.on->Translated(gp_Vec2d(q.shift, 0))); };
      // A seam lies on the face twice, once each way.
      const Piece* other = nullptr;
      for (const Piece& q : pieces)
        if (&q != &p && q.edge.IsSame(p.edge)) other = &q;
      const double tol = BRep_Tool::Tolerance(p.edge);
      if (other == nullptr) bb.UpdateEdge(p.edge, moved(p), s, loc, tol);
      else if (p.edge.Orientation() == TopAbs_FORWARD) bb.UpdateEdge(p.edge, moved(p), moved(*other), s, loc, tol);
      bb.Add(wire, p.edge);
    }
    wire.Closed(true);
    wire.Orientation(old.Orientation());
    TopoDS_Face open = f;
    const bool was_free = open.Free();
    open.Free(true);
    bb.Remove(open, old);
    bb.Add(open, wire);
    open.Free(was_free);
  }
}

// A STEP file keeps only an edge's curve in space, and OCCT lays it on the face's surface again. A spline surface can run
// a little past a whole turn (the rim of a scaled dome), so points near its seam lie on it twice: an end put on the wrong
// one sends the curve swinging across the face, which then can't be filled (#157). Such a curve is drawn again through the
// edge's points, from where it's right outwards. True when the corners' tolerances need working out again.
static bool redraw_strays(const TopoDS_Face& face) {
  TopLoc_Location loc;
  const Handle(Geom_Surface)& s = BRep_Tool::Surface(face, loc);
  if (s.IsNull() || !free_form(s)) return false;
  bool redrawn = false;
  const Handle(Geom_Surface) placed = BRep_Tool::Surface(face);
  double u0, u1, v0, v1;
  placed->Bounds(u0, u1, v0, v1);
  Handle(ShapeAnalysis_Surface) finder;
  for (TopExp_Explorer ex(face, TopAbs_EDGE); ex.More(); ex.Next()) {
    const TopoDS_Edge& e = TopoDS::Edge(ex.Current());
    if (BRep_Tool::Degenerated(e)) continue;
    double f, l, f3, l3;
    const Handle(Geom2d_Curve) on = BRep_Tool::CurveOnSurface(e, s, loc, f, l);
    const Handle(Geom_Curve) c = BRep_Tool::Curve(e, f3, l3);
    if (on.IsNull() || c.IsNull() || std::abs(f - f3) > 1e-9 || std::abs(l - l3) > 1e-9) continue;
    const double tol = BRep_Tool::Tolerance(e);
    auto off = [&](const Handle(Geom2d_Curve)& flat, double t) {
      const gp_Pnt2d p = flat->Value(t);
      return placed->Value(p.X(), p.Y()).Distance(c->Value(t));
    };
    const int n = 33;
    auto at = [&](int i) { return f + (l - f) * i / (n - 1); };
    // The right point nearest the middle: an end can be on the wrong side and still be the same point.
    int right = -1;
    double worst = 0;
    for (int i = 0; i < n; ++i) {
      const double d = off(on, at(i));
      worst = std::max(worst, d);
      if (d < 10 * tol + 1e-3 && (right < 0 || std::abs(2 * i - n + 1) < std::abs(2 * right - n + 1))) right = i;
    }
    // It can swing within its first or last span alone.
    if (const auto spans = Handle(Geom2d_BSplineCurve)::DownCast(on); !spans.IsNull()) {
      double first = l, last = f;
      for (int i = 1; i <= spans->NbKnots(); ++i) {
        const double k = spans->Knot(i);
        if (k > f + 1e-9 && k < first) first = k;
        if (k < l - 1e-9 && k > last) last = k;
      }
      worst = std::max({worst, off(on, (f + first) / 2), off(on, (last + l) / 2)});
    }
    if (worst < 10 * tol + 1e-3 || right < 0) continue;
    if (finder.IsNull()) finder = new ShapeAnalysis_Surface(placed);
    Handle(TColgp_HArray1OfPnt2d) points = new TColgp_HArray1OfPnt2d(1, n);
    Handle(TColStd_HArray1OfReal) params = new TColStd_HArray1OfReal(1, n);
    for (int i = 0; i < n; ++i) params->SetValue(i + 1, at(i));
    points->SetValue(right + 1, on->Value(at(right)));
    // Closest to `p`, from a place close by. OCCT's own search can come back with the seam's other side.
    auto next = [&](const gp_Pnt2d& near_by, const gp_Pnt& p) {
      gp_Pnt2d uv = near_by;
      for (int k = 0; k < 20; ++k) {
        gp_Pnt q;
        gp_Vec du, dv;
        placed->D1(uv.X(), uv.Y(), q, du, dv);
        const gp_Vec d(q, p);
        if (d.Magnitude() < 1e-9) break;
        const double a = du.Dot(du), b = du.Dot(dv), e2 = dv.Dot(dv), det = a * e2 - b * b;
        if (det <= 1e-14 * a * e2) break;
        const double x = d.Dot(du), y = d.Dot(dv);
        uv.SetCoord(std::clamp(uv.X() + (x * e2 - y * b) / det, u0, u1), std::clamp(uv.Y() + (y * a - x * b) / det, v0, v1));
      }
      return placed->Value(uv.X(), uv.Y()).Distance(p) < 10 * tol + 1e-3 ? uv : finder->NextValueOfUV(near_by, p, 1e-6);
    };
    for (int i = right + 1; i < n; ++i) points->SetValue(i + 1, next(points->Value(i), c->Value(at(i))));
    for (int i = right - 1; i >= 0; --i) points->SetValue(i + 1, next(points->Value(i + 2), c->Value(at(i))));
    Geom2dAPI_Interpolate through(points, params, Standard_False, 1e-12);
    through.Perform();
    if (!through.IsDone()) continue;
    double left = 0;
    for (int i = 0; i <= 200; ++i) left = std::max(left, off(through.Curve(), f + (l - f) * i / 200));
    if (left > 0.1 * worst) continue;
    BRep_Builder bb;
    // A seam's two curves are put on one side here, and `part_seam` takes one to the other.
    if (!BRep_Tool::IsClosed(e, s, loc)) bb.UpdateEdge(e, through.Curve(), s, loc, std::max(tol, left));
    else bb.UpdateEdge(e, through.Curve(), Handle(Geom2d_Curve)::DownCast(through.Curve()->Copy()), s, loc, std::max(tol, left));
    bb.Range(e, s, loc, f, l);
    for (TopExp_Explorer x(e, TopAbs_VERTEX); x.More(); x.Next())
      Handle(BRep_TVertex)::DownCast(x.Current().TShape())->Tolerance(BRep_Tool::Tolerance(e));
    redrawn = true;
  }
  return redrawn;
}

// A dome's face goes from its rim up a seam to the tip, back down the seam. When a spline surface's two sides don't meet to
// the last digit, OCCT takes the seam read from a file for a stray pair of edges and drops it: the rim alone closes round
// nothing on the surface, and the face fills in wrongly (#157). The seam and the tip are put back.
static void close_dome(const TopoDS_Face& whole) {
  const TopoDS_Face face = TopoDS::Face(whole.Oriented(TopAbs_FORWARD));
  TopLoc_Location loc;
  const Handle(Geom_Surface)& s = BRep_Tool::Surface(face, loc);
  if (s.IsNull() || !free_form(s)) return;
  std::vector<TopoDS_Shape> wires, edges;
  for (TopoDS_Iterator w(face); w.More(); w.Next()) wires.push_back(w.Value());
  if (wires.size() != 1 || wires[0].ShapeType() != TopAbs_WIRE) return;
  for (TopoDS_Iterator e(wires[0]); e.More(); e.Next()) edges.push_back(e.Value());
  if (edges.size() != 1) return;
  const TopoDS_Edge rim = TopoDS::Edge(edges[0]);
  if (BRep_Tool::Degenerated(rim) || BRep_Tool::IsClosed(rim, s, loc)) return;
  const TopoDS_Vertex corner = TopExp::FirstVertex(rim);
  if (corner.IsNull() || !corner.IsSame(TopExp::LastVertex(rim))) return;
  double f, l, u0, u1, v0, v1;
  const Handle(Geom2d_Curve) on = BRep_Tool::CurveOnSurface(rim, s, loc, f, l);
  if (on.IsNull()) return;
  s->Bounds(u0, u1, v0, v1);
  gp_Pnt2d from = on->Value(f), to = on->Value(l);
  if (rim.Orientation() == TopAbs_REVERSED) std::swap(from, to);
  // The surface can run a little past its whole turn.
  const double turn = std::abs(to.X() - from.X()), flat = 1e-6 * (v1 - v0);
  if (turn < 0.9 * (u1 - u0) || std::abs(to.Y() - from.Y()) > flat) return;
  u0 = std::min(from.X(), to.X()), u1 = std::max(from.X(), to.X());
  const double same = 1e-4, v = from.Y();
  auto width = [&](double at) {
    const gp_Pnt p = s->Value(u0, at);
    double w = 0;
    for (int i = 1; i < 16; ++i) w = std::max(w, s->Value(u0 + turn * i / 16, at).Distance(p));
    return w;
  };
  // Where the surface first closes to a point on the way to one of its ends. An offset one can run on past it.
  auto find_tip = [&](double end, double& tip) {
    const int steps = 256;
    const double step = (end - v) / steps;
    double before = width(v), here = width(v + step);
    for (int i = 1; i <= steps; ++i) {
      const double after = i < steps ? width(v + step * (i + 1)) : Precision::Infinite();
      if (here <= before && here <= after) {
        double a = v + step * (i - 1), b = i < steps ? v + step * (i + 1) : end;
        for (int k = 0; k < 80; ++k) {
          const double m = a + (b - a) / 3, n = b - (b - a) / 3;
          if (width(m) < width(n)) b = n;
          else a = m;
        }
        tip = width(end) <= width(a) && i == steps ? end : (a + b) / 2;
        if (width(tip) < same) return true;
      }
      before = here, here = after;
    }
    return false;
  };
  // The face is on the left of its rim and ends in a point there, or on the right when it was turned round (`inside_out`).
  const double left = to.X() < from.X() ? v0 : v1;
  double tip = left;
  if (!find_tip(left, tip) && !find_tip(v0 + v1 - left, tip)) return;
  if (std::abs(v - tip) < flat) return;
  for (int i = 1; i <= 16; ++i) {
    const double at = tip + (v - tip) * i / 16;
    if (s->Value(u0, at).Distance(s->Value(u1, at)) > same) return;
  }
  const double tol = std::max(BRep_Tool::Tolerance(rim), same);
  const double low = std::min(v, tip), high = std::max(v, tip);
  BRep_Builder bb;
  TopoDS_Vertex end;
  bb.MakeVertex(end, s->Value(u0, tip).Transformed(loc.Transformation()), tol);
  auto up = [](double u) -> Handle(Geom2d_Curve) { return new Geom2d_Line(gp_Pnt2d(u, 0), gp_Dir2d(0, 1)); };
  const bool rises = tip < v;
  TopoDS_Edge seam;
  bb.MakeEdge(seam, s->UIso(from.X()), loc, tol);
  bb.UpdateEdge(seam, up(rises ? from.X() : to.X()), up(rises ? to.X() : from.X()), s, loc, tol);
  bb.Range(seam, low, high);
  bb.Add(seam, (rises ? end : corner).Oriented(TopAbs_FORWARD));
  bb.Add(seam, (rises ? corner : end).Oriented(TopAbs_REVERSED));
  TopoDS_Edge point;
  bb.MakeEdge(point);
  bb.UpdateEdge(point, Handle(Geom2d_Curve)(new Geom2d_Line(gp_Pnt2d(0, tip), gp_Dir2d(1, 0))), s, loc, tol);
  bb.Degenerated(point, true);
  bb.Range(point, s, loc, std::min(from.X(), to.X()), std::max(from.X(), to.X()));
  bb.Add(point, end.Oriented(TopAbs_FORWARD));
  bb.Add(point, end.Oriented(TopAbs_REVERSED));
  bb.UpdateVertex(corner, tol);
  // In the order they're gone round, as the wire lies in the face.
  TopoDS_Wire wire;
  bb.MakeWire(wire);
  bb.Add(wire, rim);
  bb.Add(wire, seam.Oriented(rises ? TopAbs_REVERSED : TopAbs_FORWARD));
  bb.Add(wire, point.Oriented(from.X() > to.X() ? TopAbs_FORWARD : TopAbs_REVERSED));
  bb.Add(wire, seam.Oriented(rises ? TopAbs_FORWARD : TopAbs_REVERSED));
  wire.Closed(true);
  TopoDS_Face open = face;
  const bool was_free = open.Free();
  open.Free(true);
  bb.Remove(open, wires[0]);
  bb.Add(open, wire);
  open.Free(was_free);
}

// The seam of a band lies on its surface twice, a turn apart. On a spline surface that runs past its whole turn OCCT can read
// both from a file onto the same side, and widens the corners until they reach over the gap (#157). The one that doesn't
// start where the edge before it stopped goes to the other side. True when the corners' tolerances need working out again.
static bool part_seam(const TopoDS_Face& whole) {
  const TopoDS_Face face = TopoDS::Face(whole.Oriented(TopAbs_FORWARD));
  TopLoc_Location loc;
  const Handle(Geom_Surface)& s = BRep_Tool::Surface(face, loc);
  if (s.IsNull() || !free_form(s)) return false;
  struct Piece {
    TopoDS_Edge edge;
    Handle(Geom2d_Curve) on;
    gp_Pnt2d from, to;
  };
  double u0, u1, v0, v1;
  s->Bounds(u0, u1, v0, v1);
  const double slack = 1e-5 * (u1 - u0);
  bool parted = false;
  for (TopoDS_Iterator w(face); w.More(); w.Next()) {
    if (w.Value().ShapeType() != TopAbs_WIRE) continue;
    std::vector<Piece> pieces;
    for (TopoDS_Iterator e(w.Value()); e.More(); e.Next()) {
      Piece p{TopoDS::Edge(e.Value()), {}, {}, {}};
      double f, l;
      p.on = BRep_Tool::CurveOnSurface(p.edge, s, loc, f, l);
      if (p.on.IsNull()) return parted;
      p.from = p.on->Value(f), p.to = p.on->Value(l);
      if (p.edge.Orientation() == TopAbs_REVERSED) std::swap(p.from, p.to);
      pieces.push_back(p);
    }
    const size_t n = pieces.size();
    if (n < 3) continue;
    for (size_t i = 0; i < n; ++i)
      for (size_t j = i + 1; j < n; ++j) {
        Piece &a = pieces[i], &b = pieces[j];
        if (!a.edge.IsSame(b.edge) || a.edge.Orientation() == b.edge.Orientation()) continue;
        if (a.from.Distance(b.to) > slack || a.to.Distance(b.from) > slack) continue;
        // How far each is from where it should be.
        auto gap = [&](size_t k) {
          const gp_Vec2d in(pieces[k].from, pieces[(k + n - 1) % n].to), out(pieces[k].to, pieces[(k + 1) % n].from);
          return (in - out).Magnitude() < slack && std::abs(in.Y()) < 1e-5 * (v1 - v0) ? in.X() : Precision::Infinite();
        };
        const double ga = gap(i), gb = gap(j);
        const bool first = std::abs(ga) > std::abs(gb);
        const double shift = first ? ga : gb;
        if (std::abs(first ? gb : ga) > slack || std::abs(shift) < 0.5 * (u1 - u0) || Precision::IsInfinite(shift)) continue;
        Piece& stray = first ? a : b;
        bool same = true;
        for (int k = 0; k <= 16 && same; ++k) {
          const double t = k / 16.0, u = stray.from.X() * (1 - t) + stray.to.X() * t, v = stray.from.Y() * (1 - t) + stray.to.Y() * t;
          same = u + shift > u0 - slack && u + shift < u1 + slack && s->Value(u, v).Distance(s->Value(u + shift, v)) < 1e-4;
        }
        if (!same) continue;
        stray.on = Handle(Geom2d_Curve)::DownCast(stray.on->Translated(gp_Vec2d(shift, 0)));
        const Piece &up = a.edge.Orientation() == TopAbs_FORWARD ? a : b, &down = &up == &a ? b : a;
        BRep_Builder().UpdateEdge(a.edge, up.on, down.on, s, loc, BRep_Tool::Tolerance(a.edge));
        for (TopExp_Explorer x(a.edge, TopAbs_VERTEX); x.More(); x.Next())
          Handle(BRep_TVertex)::DownCast(x.Current().TShape())->Tolerance(BRep_Tool::Tolerance(a.edge));
        parted = true;
      }
  }
  return parted;
}

// Adds a shape's parts to it again, in the same order, those that `turned` picks the other way round.
template <class Turned>
static void turn_parts(TopoDS_Shape parent, Turned&& turned) {
  parent.Orientation(TopAbs_FORWARD);
  parent.Location(TopLoc_Location());
  std::vector<TopoDS_Shape> parts;
  for (TopoDS_Iterator it(parent); it.More(); it.Next()) parts.push_back(it.Value());
  BRep_Builder bb;
  const bool was_free = parent.Free();
  parent.Free(true);
  for (const TopoDS_Shape& p : parts) bb.Remove(parent, p);
  for (size_t i = 0; i < parts.size(); ++i) bb.Add(parent, turned(i, parts[i]) ? parts[i].Reversed() : parts[i]);
  parent.Free(was_free);
}

// The seams of a face, each once.
static std::vector<TopoDS_Edge> seams_of(const TopoDS_Face& face) {
  TopTools_IndexedMapOfShape edges;
  TopExp::MapShapes(face, TopAbs_EDGE, edges);
  std::vector<TopoDS_Edge> seams;
  for (int i = 1; i <= edges.Extent(); ++i)
    if (BRep_Tool::IsClosed(TopoDS::Edge(edges(i)), face)) seams.push_back(TopoDS::Edge(edges(i).Oriented(TopAbs_FORWARD)));
  return seams;
}

// A seam's two curves on the face's surface go to each other's direction.
static void swap_seam(const TopoDS_Face& whole, const TopoDS_Edge& e) {
  const TopoDS_Face face = TopoDS::Face(whole.Oriented(TopAbs_FORWARD));
  double f, l;
  const Handle(Geom2d_Curve) up = BRep_Tool::CurveOnSurface(e, face, f, l);
  const Handle(Geom2d_Curve) down = BRep_Tool::CurveOnSurface(TopoDS::Edge(e.Reversed()), face, f, l);
  BRep_Builder().UpdateEdge(e, down, up, face, BRep_Tool::Tolerance(e));
}

// Twice the area the face's one wire goes round on its spline surface, below 0 when it goes the wrong way. Nothing when the
// wire doesn't close there.
static std::optional<double> gone_round(const TopoDS_Face& whole) {
  const TopoDS_Face face = TopoDS::Face(whole.Oriented(TopAbs_FORWARD));
  TopLoc_Location loc;
  const Handle(Geom_Surface)& s = BRep_Tool::Surface(face, loc);
  double u0, u1, v0, v1, area = 0;
  s->Bounds(u0, u1, v0, v1);
  std::vector<std::pair<gp_Pnt2d, gp_Pnt2d>> ends;
  for (TopoDS_Iterator w(face); w.More(); w.Next())
    for (TopoDS_Iterator e(w.Value()); e.More(); e.Next()) {
      const TopoDS_Edge edge = TopoDS::Edge(e.Value());
      double f, l;
      const Handle(Geom2d_Curve) on = BRep_Tool::CurveOnSurface(edge, s, loc, f, l);
      if (on.IsNull()) return {};
      if (edge.Orientation() == TopAbs_REVERSED) std::swap(f, l);
      const int steps = 64;
      const gp_Pnt2d from = on->Value(f);
      gp_Pnt2d p = from;
      for (int i = 1; i <= steps; ++i) {
        const gp_Pnt2d q = on->Value(f + (l - f) * i / steps);
        area += (p.X() - u0) * (q.Y() - v0) - (q.X() - u0) * (p.Y() - v0);
        p = q;
      }
      ends.push_back({from, p});
    }
  for (size_t i = 0; i < ends.size(); ++i) {
    const gp_Pnt2d a = ends[i].second, b = ends[(i + 1) % ends.size()].first;
    if (std::abs(a.X() - b.X()) > 1e-4 * (u1 - u0) || std::abs(a.Y() - b.Y()) > 1e-4 * (v1 - v0)) return {};
  }
  return area;
}

// The edges of the face's wires that are only a point on its surface, the other way round.
static void turn_tips(const TopoDS_Face& face) {
  for (TopoDS_Iterator w(face); w.More(); w.Next())
    turn_parts(w.Value(), [](size_t, const TopoDS_Shape& e) { return BRep_Tool::Degenerated(TopoDS::Edge(e)); });
}

// Whether the face's one wire runs round its spline surface the wrong way. OCCT can turn the wire of such a face round when
// it reads it from a file (#157), sometimes with the face or the rest of its solid. A seam's curves and a tip don't always
// go with it: then the wire doesn't close until they do.
static bool inside_out(const TopoDS_Face& face) {
  TopLoc_Location loc;
  const Handle(Geom_Surface)& s = BRep_Tool::Surface(face, loc);
  if (s.IsNull() || !free_form(s)) return false;
  int wires = 0;
  for (TopoDS_Iterator w(face); w.More(); w.Next())
    if (w.Value().ShapeType() != TopAbs_WIRE || ++wires > 1) return false;
  // As it is, then with some or all of the seams swapped and the tips turned.
  std::optional<double> area = gone_round(face);
  if (area) return *area < 0;
  const std::vector<TopoDS_Edge> seams = seams_of(face);
  if (seams.size() > 4) return false;
  const unsigned tips = 1u << seams.size(), all = 2 * tips;
  unsigned now = 0;
  auto set = [&](unsigned to) {
    for (size_t k = 0; k < seams.size(); ++k)
      if ((now ^ to) >> k & 1) swap_seam(face, seams[k]);
    if ((now ^ to) & tips) turn_tips(face);
    now = to;
  };
  for (unsigned m = 1; m < all && !area; ++m) {
    set(m);
    area = gone_round(face);
  }
  if (!area) set(0);
  return area && *area < 0;
}

// Where one edge of a free-form face stops and the next starts, their curves on the surface can end a hair apart, further than
// the corner between them reaches there: it covers the gap in space, but OCCT's cuts and unions look on the surface, by its
// steepest place, find the outline open and drop the whole face (#157). Such a corner is widened to reach over it.
static void cover_corners(const TopoDS_Face& whole) {
  const TopoDS_Face face = TopoDS::Face(whole.Oriented(TopAbs_FORWARD));
  TopLoc_Location loc;
  const Handle(Geom_Surface)& s = BRep_Tool::Surface(face, loc);
  if (s.IsNull() || !free_form(s)) return;
  const BRepAdaptor_Surface on(face, Standard_False);
  const double du = on.UResolution(1.0), dv = on.VResolution(1.0);
  if (!(du > 0 && dv > 0)) return;
  for (TopoDS_Iterator w(face); w.More(); w.Next()) {
    if (w.Value().ShapeType() != TopAbs_WIRE) continue;
    struct End {
      TopoDS_Vertex corner;
      gp_Pnt2d at;
    };
    std::vector<End> starts, stops;
    for (TopoDS_Iterator e(w.Value()); e.More(); e.Next()) {
      const TopoDS_Edge edge = TopoDS::Edge(e.Value());
      double f, l;
      const Handle(Geom2d_Curve) flat = BRep_Tool::CurveOnSurface(edge, s, loc, f, l);
      if (flat.IsNull()) return;
      if (edge.Orientation() == TopAbs_REVERSED) std::swap(f, l);
      starts.push_back({TopExp::FirstVertex(edge, Standard_True), flat->Value(f)});
      stops.push_back({TopExp::LastVertex(edge, Standard_True), flat->Value(l)});
    }
    for (const End& a : stops)
      for (const End& b : starts) {
        if (a.corner.IsNull() || !a.corner.IsSame(b.corner)) continue;
        const double gap = std::max(std::abs(a.at.X() - b.at.X()) / du, std::abs(a.at.Y() - b.at.Y()) / dv);
        if (gap < 1e-3) BRep_Builder().UpdateVertex(a.corner, 1.1 * gap);
      }
  }
}

// Turns the faces of a shell that don't go with their neighbours: an edge runs one way in one of its two faces and the other
// way in the other. The first face is taken as it is, as OCCT does when it reads them.
static void agree(const TopoDS_Shape& shell) {
  std::vector<TopoDS_Shape> faces;
  for (TopoDS_Iterator it(shell.Oriented(TopAbs_FORWARD)); it.More(); it.Next()) faces.push_back(it.Value());
  struct Use {
    size_t face;
    bool forward;
  };
  TopTools_IndexedMapOfShape edges;
  std::vector<std::vector<Use>> uses;
  for (size_t i = 0; i < faces.size(); ++i)
    for (TopExp_Explorer e(faces[i], TopAbs_EDGE); e.More(); e.Next()) {
      if (BRep_Tool::Degenerated(TopoDS::Edge(e.Current()))) continue;
      const size_t k = size_t(edges.Add(e.Current())) - 1;
      if (k == uses.size()) uses.emplace_back();
      uses[k].push_back({i, e.Current().Orientation() == TopAbs_FORWARD});
    }
  std::vector<std::vector<std::pair<size_t, bool>>> beside(faces.size());
  for (const auto& u : uses) {
    if (u.size() != 2 || u[0].face == u[1].face) continue;
    const bool same = u[0].forward == u[1].forward;
    beside[u[0].face].push_back({u[1].face, same});
    beside[u[1].face].push_back({u[0].face, same});
  }
  std::vector<int> turn(faces.size(), -1);
  for (size_t first = 0; first < faces.size(); ++first) {
    if (turn[first] >= 0) continue;
    turn[first] = 0;
    std::vector<size_t> next{first};
    while (!next.empty()) {
      const size_t f = next.back();
      next.pop_back();
      for (const auto& [other, same] : beside[f]) {
        if (turn[other] >= 0) continue;
        turn[other] = same ? 1 - turn[f] : turn[f];
        next.push_back(other);
      }
    }
  }
  if (std::find(turn.begin(), turn.end(), 1) != turn.end())
    turn_parts(shell, [&](size_t i, const TopoDS_Shape&) { return turn[i] == 1; });
}

template <class Is>
static bool any_face(const TopoDS_Shape& s, Is&& is) {
  for (TopExp_Explorer f(s, TopAbs_FACE); f.More(); f.Next())
    if (is(TopoDS::Face(f.Current()))) return true;
  return false;
}

static bool is_free(const TopoDS_Face& f) {
  TopLoc_Location loc;
  const Handle(Geom_Surface)& s = BRep_Tool::Surface(f, loc);
  return !s.IsNull() && free_form(s);
}

// Turns the shells of a solid that are inside out: the outer one goes round what's in it, and one inside that, a void, the
// other way. When none of its faces were `turned`, only voids of free-form faces are in doubt, and measuring the rest of a
// big body takes a while: the outer shell is then the one with the biggest box.
static void set_shells(const TopoDS_Shape& solid, bool turned) {
  struct Shell {
    TopoDS_Shape shape;
    double volume = 0;
    Bnd_Box box;
  };
  std::vector<Shell> shells;
  size_t outer = 0;
  // One that lies reversed in what holds it has its shells the other way round.
  const double way = solid.Orientation() == TopAbs_REVERSED ? -1.0 : 1.0;
  for (TopoDS_Iterator it(solid.Oriented(TopAbs_FORWARD)); it.More(); it.Next()) {
    Shell s;
    s.shape = it.Value();
    if (it.Value().ShapeType() == TopAbs_SHELL && BRep_Tool::IsClosed(it.Value())) {
      BRepBndLib::Add(it.Value(), s.box);
    }
    shells.push_back(s);
  }
  auto size_of = [](const Bnd_Box& box) { return box.IsVoid() ? 0.0 : std::sqrt(box.SquareExtent()); };
  if (!turned)
    for (size_t i = 1; i < shells.size(); ++i)
      if (size_of(shells[i].box) > size_of(shells[outer].box)) outer = i;
  for (size_t i = 0; i < shells.size(); ++i) {
    Shell& s = shells[i];
    if (s.box.IsVoid() || (!turned && (i == outer || !any_face(s.shape, is_free)))) continue;
    GProp_GProps props;
    if (dense_bsplines(s.shape))
      BRepGProp::VolumeProperties(meshed_copy(s.shape, std::max(0.02, size_of(s.box) * 2e-3), 0.35), props, Standard_False, Standard_False, Standard_True);
    else BRepGProp::VolumeProperties(s.shape, props);
    s.volume = way * props.Mass();
    if (turned && std::abs(s.volume) > std::abs(shells[outer].volume)) outer = i;
  }
  // By its corners: the box round a spline face can be a good deal bigger than the face.
  auto within = [](const TopoDS_Shape& shell, const Bnd_Box& out) {
    if (out.IsVoid()) return false;
    for (TopExp_Explorer v(shell, TopAbs_VERTEX); v.More(); v.Next())
      if (out.IsOut(BRep_Tool::Pnt(TopoDS::Vertex(v.Current())))) return false;
    return true;
  };
  std::vector<bool> turn;
  for (size_t i = 0; i < shells.size(); ++i) {
    const bool is_void = i != outer && within(shells[i].shape, shells[outer].box);
    turn.push_back(is_void ? shells[i].volume > 0 : shells[i].volume < 0);
  }
  if (std::find(turn.begin(), turn.end(), true) != turn.end())
    turn_parts(solid, [&](size_t i, const TopoDS_Shape&) { return bool(turn[i]); });
}

// Turns the wires of these faces round, and then what no longer goes together: the faces in their shells, and shells that
// are left with their inside out. OCCT can also turn a whole void of free-form faces round by itself.
static void turn_round(const TopoDS_Shape& shape, const TopTools_MapOfShape& faces) {
  for (TopTools_MapIteratorOfMapOfShape it(faces); it.More(); it.Next()) {
    const TopoDS_Face face = TopoDS::Face(it.Value());
    turn_parts(face, [](size_t, const TopoDS_Shape& w) { return w.ShapeType() == TopAbs_WIRE; });
    for (const TopoDS_Edge& e : seams_of(face)) swap_seam(face, e);
  }
  auto is_turned = [&](const TopoDS_Face& f) { return faces.Contains(f.Located(TopLoc_Location())); };
  TopTools_IndexedMapOfShape shells, solids;
  TopExp::MapShapes(shape, TopAbs_SHELL, shells);
  for (int i = 1; i <= shells.Extent(); ++i)
    if (any_face(shells(i), is_turned)) agree(shells(i));
  TopExp::MapShapes(shape, TopAbs_SOLID, solids);
  for (int i = 1; i <= solids.Extent(); ++i)
    if (const bool turned = any_face(solids(i), is_turned); turned || solids(i).NbChildren() > 1) set_shells(solids(i), turned);
}

static const TopoDS_Shape& unwound(const TopoDS_Shape& shape) {
  TopTools_IndexedMapOfShape faces;
  TopExp::MapShapes(shape, TopAbs_FACE, faces);
  bool loose = false;
  TopTools_MapOfShape wrong;
  for (int i = 1; i <= faces.Extent(); ++i) {
    try {
      unwind_band(TopoDS::Face(faces(i)));
      loose |= redraw_strays(TopoDS::Face(faces(i)));
      close_dome(TopoDS::Face(faces(i)));
      loose |= part_seam(TopoDS::Face(faces(i)));
      if (inside_out(TopoDS::Face(faces(i)))) wrong.Add(faces(i).Located(TopLoc_Location()));
    } catch (const Standard_Failure&) {
      loose = true;
    }
  }
  try {
    turn_round(shape, wrong);
  } catch (const Standard_Failure&) {
  }
  try {
    if (loose) BRepLib::UpdateTolerances(shape);
  } catch (const Standard_Failure&) {
  }
  for (int i = 1; i <= faces.Extent(); ++i) {
    try {
      cover_corners(TopoDS::Face(faces(i)));
    } catch (const Standard_Failure&) {
    }
  }
  return shape;
}

extern "C" {

// The surface's normal at each point of the mesh, as BRepLib_ToolTriangulatedShape::ComputeNormals gives it, but
// keeping the surface's working between points: it starts over for each, a quarter of an import's time on dense
// free-form surfaces. Points where the surface pinches are left to it.
static void normals_of(const TopoDS_Face& face, const Handle(Poly_Triangulation)& tri) {
  if (!tri->HasUVNodes()) return BRepLib_ToolTriangulatedShape::ComputeNormals(face, tri);
  BRepAdaptor_Surface surface(TopoDS::Face(face.Located(TopLoc_Location())), Standard_False);
  std::vector<gp_Dir> normals;
  normals.reserve(size_t(tri->NbNodes()));
  for (int i = 1; i <= tri->NbNodes(); ++i) {
    const gp_Pnt2d uv = tri->UVNode(i);
    gp_Pnt p;
    gp_Vec du, dv;
    surface.D1(uv.X(), uv.Y(), p, du, dv);
    const double lu = du.Magnitude(), lv = dv.Magnitude();
    const gp_Vec n = du.Crossed(dv);
    if (!(lu > 1e-7 && lv > 1e-7 && n.Magnitude() > 1e-6 * lu * lv)) return BRepLib_ToolTriangulatedShape::ComputeNormals(face, tri);
    normals.emplace_back(n);
  }
  tri->AddNormals();
  for (int i = 1; i <= tri->NbNodes(); ++i) tri->SetNormal(i, normals[size_t(i - 1)]);
}

// How many triangles a mesh of the shape at `deflection` has, made on a copy (the shape keeps its own), and the
// diagonal of its box: for choosing a display deflection that keeps huge free-form bodies to a sane triangle count.
int sk_mesh_estimate(const SkShape* s, double deflection, double angle, double* diagonal, long* triangles) {
  return guard([&] {
    Bnd_Box box;
    BRepBndLib::Add(s->shape, box, Standard_False);
    *diagonal = box.IsVoid() ? 0.0 : std::sqrt(box.SquareExtent());
    *triangles = 0;
    if (deflection <= 0.0) return 0;
    TopoDS_Shape copy = meshed_copy(s->shape, deflection, angle);
    long n = 0;
    for (TopExp_Explorer ex(copy, TopAbs_FACE); ex.More(); ex.Next()) {
      TopLoc_Location loc;
      Handle(Poly_Triangulation) tri = BRep_Tool::Triangulation(TopoDS::Face(ex.Current()), loc);
      if (!tri.IsNull()) n += tri->NbTriangles();
    }
    *triangles = n;
    return 0;
  });
}

// `fresh`: on a copy without the triangles the shape already has (those are kept when they are finer than asked, so a
// coarser mesh never came of it).
int sk_tessellate(const SkShape* s, double deflection, double angle, int fresh, SkMesh** out) {
  return guard([&] {
    // A body that is nothing but triangles shows those.
    TopoDS_Shape shape = !fresh && meshed_at(s->shape, deflection) ? s->shape : meshed_copy(s->shape, deflection, angle);
    auto mesh = new SkMesh();
    TopTools_IndexedMapOfShape faces;
    TopExp::MapShapes(shape, TopAbs_FACE, faces);
    for (int fi = 1; fi <= faces.Extent(); ++fi) {
      const TopoDS_Face& face = TopoDS::Face(faces(fi));
      TopLoc_Location loc;
      Handle(Poly_Triangulation) tri = BRep_Tool::Triangulation(face, loc);
      if (tri.IsNull()) continue;
      if (!tri->HasNormals()) normals_of(face, tri);
      const bool reversed = face.Orientation() == TopAbs_REVERSED;
      const gp_Trsf trsf = loc.Transformation();
      const uint32_t base = static_cast<uint32_t>(mesh->positions.size() / 3);
      for (int i = 1; i <= tri->NbNodes(); ++i) {
        gp_Pnt p = tri->Node(i).Transformed(trsf);
        mesh->positions.insert(mesh->positions.end(), {float(p.X()), float(p.Y()), float(p.Z())});
        gp_Dir n = tri->HasNormals() ? tri->Normal(i).Transformed(trsf) : gp_Dir(0, 0, 1);
        if (reversed) n.Reverse();
        mesh->normals.insert(mesh->normals.end(), {float(n.X()), float(n.Y()), float(n.Z())});
      }
      for (int i = 1; i <= tri->NbTriangles(); ++i) {
        int a, b, c;
        tri->Triangle(i).Get(a, b, c);
        if (reversed) std::swap(b, c);
        mesh->indices.insert(mesh->indices.end(), {base + uint32_t(a - 1), base + uint32_t(b - 1), base + uint32_t(c - 1)});
        mesh->tri_faces.push_back(uint32_t(fi - 1));
      }
    }
    TopTools_IndexedMapOfShape edges;
    TopExp::MapShapes(s->shape, TopAbs_EDGE, edges);
    TopTools_IndexedMapOfShape face_map;
    TopExp::MapShapes(s->shape, TopAbs_FACE, face_map);
    TopTools_IndexedDataMapOfShapeListOfShape edge_to_faces;
    TopExp::MapShapesAndAncestors(s->shape, TopAbs_EDGE, TopAbs_FACE, edge_to_faces);
    for (int ei = 1; ei <= edges.Extent(); ++ei) {
      const TopoDS_Edge& edge = TopoDS::Edge(edges(ei));
      if (BRep_Tool::Degenerated(edge)) continue;
      uint32_t adj[2] = {UINT32_MAX, UINT32_MAX};
      if (edge_to_faces.Contains(edge)) {
        // A seam (the edge closing a cylinder or sphere on itself) isn't drawn, as in the reference.
        bool seam = false;
        for (TopTools_ListIteratorOfListOfShape it(edge_to_faces.FindFromKey(edge)); it.More(); it.Next())
          seam |= BRep_Tool::IsClosed(edge, TopoDS::Face(it.Value()));
        if (seam || runs_on(edge, edge_to_faces.FindFromKey(edge))) continue;
        int k = 0;
        for (TopTools_ListIteratorOfListOfShape it(edge_to_faces.FindFromKey(edge)); it.More() && k < 2; it.Next()) {
          int fi = face_map.FindIndex(it.Value());
          if (fi > 0 && (k == 0 || adj[0] != uint32_t(fi - 1))) adj[k++] = uint32_t(fi - 1);
        }
      }
      BRepAdaptor_Curve curve(edge);
      GCPnts_TangentialDeflection pts(curve, 0.1, deflection);
      std::vector<float> line;
      for (int i = 1; i <= pts.NbPoints(); ++i) {
        gp_Pnt p = pts.Value(i);
        line.insert(line.end(), {float(p.X()), float(p.Y()), float(p.Z())});
      }
      if (line.size() >= 6) {
        mesh->edges.push_back(std::move(line));
        mesh->edge_ids.push_back(uint32_t(ei - 1));
        mesh->edge_faces.push_back(adj[0]);
        mesh->edge_faces.push_back(adj[1]);
      }
    }
    *out = mesh;
    return 0;
  });
}

void sk_mesh_free(SkMesh* m) { delete m; }
size_t sk_mesh_positions_len(const SkMesh* m) { return m->positions.size(); }
const float* sk_mesh_positions(const SkMesh* m) { return m->positions.data(); }
const float* sk_mesh_normals(const SkMesh* m) { return m->normals.data(); }
size_t sk_mesh_indices_len(const SkMesh* m) { return m->indices.size(); }
const uint32_t* sk_mesh_indices(const SkMesh* m) { return m->indices.data(); }
const uint32_t* sk_mesh_tri_faces(const SkMesh* m) { return m->tri_faces.data(); }
size_t sk_mesh_edge_count(const SkMesh* m) { return m->edges.size(); }
size_t sk_mesh_edge_len(const SkMesh* m, size_t i) { return i < m->edges.size() ? m->edges[i].size() : 0; }
const float* sk_mesh_edge(const SkMesh* m, size_t i) { return i < m->edges.size() ? m->edges[i].data() : nullptr; }
uint32_t sk_mesh_edge_id(const SkMesh* m, size_t i) { return i < m->edge_ids.size() ? m->edge_ids[i] : 0; }
uint32_t sk_mesh_edge_face(const SkMesh* m, size_t i, size_t side) {
  size_t k = i * 2 + (side ? 1 : 0);
  return k < m->edge_faces.size() ? m->edge_faces[k] : UINT32_MAX;
}

// The shape as the STEP writer gets it right. An arc turned round an axis it ends on (the end of a lens, a dimple) would
// be written as its whole circle, which crosses the axis twice, and readers take the wrong side of it. As a spline, which
// is exact, the arc keeps its ends. Other shapes are returned as they are.
static TopoDS_Shape step_ready(const TopoDS_Shape& shape) {
  struct Turned { Handle(Geom_SurfaceOfRevolution) surface; Handle(Geom_Curve) arc; };
  auto turned = [](const TopoDS_Shape& f) -> Turned {
    TopLoc_Location loc;
    Handle(Geom_Surface) s = BRep_Tool::Surface(TopoDS::Face(f), loc);
    auto cut = Handle(Geom_RectangularTrimmedSurface)::DownCast(s);
    auto rev = Handle(Geom_SurfaceOfRevolution)::DownCast(cut.IsNull() ? s : cut->BasisSurface());
    if (rev.IsNull()) return {};
    auto arc = Handle(Geom_TrimmedCurve)::DownCast(rev->BasisCurve());
    Handle(Geom_Curve) whole = arc.IsNull() ? rev->BasisCurve() : arc->BasisCurve();
    if (!whole->IsKind(STANDARD_TYPE(Geom_Conic))) return {};
    if (!cut.IsNull()) {
      double u0, u1, v0, v1;
      cut->Bounds(u0, u1, v0, v1);
      if (Precision::IsInfinite(v0) || Precision::IsInfinite(v1) || (whole->IsPeriodic() && v1 - v0 > whole->Period() - 1e-9)) return {};
      return {rev, new Geom_TrimmedCurve(whole, v0, v1, Standard_True, Standard_False)};
    }
    if (arc.IsNull()) return {};
    return {rev, arc};
  };
  bool any = false;
  for (TopExp_Explorer x(shape, TopAbs_FACE); x.More() && !any; x.Next()) any = !turned(x.Current()).arc.IsNull();
  if (!any) return shape;
  TopoDS_Shape own = BRepBuilderAPI_Copy(shape, Standard_True, Standard_False).Shape();
  for (TopExp_Explorer x(own, TopAbs_FACE); x.More(); x.Next())
    if (Turned t = turned(x.Current()); !t.arc.IsNull())
      t.surface->SetBasisCurve(GeomConvert::CurveToBSplineCurve(t.arc, Convert_QuasiAngular));
  return own;
}

// schema: 0 = OCCT's default (AP214), 1 = AP203, 2 = AP214, 3 = AP242.
int sk_write_step_schema(const SkShape* const* shapes, size_t n, const char* path, int schema) {
  return guard([&] {
    DESTEP_Parameters params;
    params.InitFromStatic();
    params.WriteSchema = schema == 1 ? DESTEP_Parameters::WriteMode_StepSchema_AP203
                       : schema == 3 ? DESTEP_Parameters::WriteMode_StepSchema_AP242DIS
                                     : DESTEP_Parameters::WriteMode_StepSchema_AP214IS;
    STEPControl_Writer writer;
    writer.Model(true)->InternalParameters = params;
    for (size_t i = 0; i < n; ++i) {
      if (writer.Transfer(step_ready(shapes[i]->shape), STEPControl_AsIs, params, Standard_False) != IFSelect_RetDone) return fail("STEP transfer failed");
    }
    writer.WS()->ComputeGraph(Standard_True);
    if (writer.Write(path) != IFSelect_RetDone) return fail("could not write STEP file");
    return 0;
  });
}

int sk_write_step(const SkShape* const* shapes, size_t n, const char* path) {
  return guard([&] {
    STEPControl_Writer writer;
    // The graph of the whole model is worked out once, after the last shape: doing it after each (the default)
    // goes over everything written so far every time, minutes for a project of a couple of thousand bodies.
    for (size_t i = 0; i < n; ++i) {
      if (writer.Transfer(step_ready(shapes[i]->shape), STEPControl_AsIs, Standard_False) != IFSelect_RetDone) return fail("STEP transfer failed");
    }
    writer.WS()->ComputeGraph(Standard_True);
    if (writer.Write(path) != IFSelect_RetDone) return fail("could not write STEP file");
    return 0;
  });
}

// Reads a STEP file. Each solid becomes one shape; a file without solids yields its root shape.
int sk_read_step(const char* path, SkShape*** out, size_t* n) {
  return guard([&] {
    STEPControl_Reader reader;
    if (!read_step_file(reader, path)) return fail("could not read STEP file");
    reader.TransferRoots();
    TopoDS_Shape root = reader.OneShape();
    if (root.IsNull()) return fail("STEP file has no shapes");
    std::vector<TopoDS_Shape> parts;
    for (TopExp_Explorer ex(root, TopAbs_SOLID); ex.More(); ex.Next()) parts.push_back(ex.Current());
    if (parts.empty()) parts.push_back(root);
    auto arr = new SkShape*[parts.size()];
    for (size_t i = 0; i < parts.size(); ++i) arr[i] = new SkShape{unwound(parts[i])};
    *out = arr;
    *n = parts.size();
    return 0;
  });
}

// Reads a STEP file one shape per root, as `sk_write_step` wrote them: a project's bodies come back one each,
// whatever they are (a solid, several solids in one body, a surface).
int sk_read_step_roots(const char* path, SkShape*** out, size_t* n) {
  return guard([&] {
    STEPControl_Reader reader;
    if (!read_step_file(reader, path)) return fail("could not read STEP file");
    reader.TransferRoots();
    const int m = reader.NbShapes();
    if (m <= 0) return fail("STEP file has no shapes");
    auto arr = new SkShape*[static_cast<size_t>(m)];
    for (int i = 1; i <= m; ++i) arr[i - 1] = new SkShape{unwound(reader.Shape(i))};
    *out = arr;
    *n = static_cast<size_t>(m);
    return 0;
  });
}

// ---- STEP with names, colors and assembly structure (XCAF) ----

thread_local std::string g_meta;

const char* sk_last_meta() { return g_meta.c_str(); }

namespace {

// A label's name as UTF-8, tabs and line breaks turned to spaces (they separate the metadata fields).
std::string label_name(const TDF_Label& l) {
  Handle(TDataStd_Name) n;
  if (l.IsNull() || !l.FindAttribute(TDataStd_Name::GetID(), n)) return std::string();
  const TCollection_ExtendedString& e = n->Get();
  std::string out(static_cast<size_t>(e.LengthOfCString()) + 1, '\0');
  Standard_PCharacter buf = &out[0];
  int len = e.ToUTF8CString(buf);
  out.resize(len > 0 ? static_cast<size_t>(len) : 0);
  for (char& c : out) if (c == '\t' || c == '\n' || c == '\r' || c == '\x1f') c = ' ';
  return out;
}

bool label_color(const Handle(XCAFDoc_ColorTool)& ct, const TDF_Label& l, Quantity_Color& c) {
  if (l.IsNull()) return false;
  return ct->GetColor(l, XCAFDoc_ColorSurf, c) || ct->GetColor(l, XCAFDoc_ColorGen, c);
}

struct Part {
  TopoDS_Shape shape;
  std::string name;
  bool colored;
  Quantity_Color color;
  std::vector<std::string> path;
  // Faces with a colour of their own other than the part's: (face index among the shape's faces, colour).
  std::vector<std::pair<int, Quantity_Color>> faces;
};

// The colours a part's shape label gives single faces of `solid` (its sub-shape labels: faces, or shells and
// solids standing for all their faces), by the face's index among the solid's faces.
std::vector<std::pair<int, Quantity_Color>> face_colors(const Handle(XCAFDoc_ShapeTool)& st, const Handle(XCAFDoc_ColorTool)& ct,
                                                       const TDF_Label& ref, const TopoDS_Shape& solid) {
  std::vector<std::pair<int, Quantity_Color>> out;
  TDF_LabelSequence subs;
  st->GetSubShapes(ref, subs);
  if (subs.IsEmpty()) return out;
  TopTools_IndexedMapOfShape faces;
  TopExp::MapShapes(solid, TopAbs_FACE, faces);
  std::vector<int> at(size_t(faces.Extent()), -1);
  for (Standard_Integer i = 1; i <= subs.Length(); ++i) {
    Quantity_Color c;
    if (!label_color(ct, subs.Value(i), c)) continue;
    TopoDS_Shape sub = st->GetShape(subs.Value(i));
    for (TopExp_Explorer ex(sub, TopAbs_FACE); ex.More(); ex.Next()) {
      int k = faces.FindIndex(ex.Current());
      if (k <= 0) continue;
      if (at[size_t(k - 1)] < 0) {
        at[size_t(k - 1)] = int(out.size());
        out.push_back({k - 1, c});
      } else if (sub.ShapeType() == TopAbs_FACE) {
        out[size_t(at[size_t(k - 1)])].second = c;  // a face's own colour wins over its shell's
      }
    }
  }
  return out;
}

void walk(const Handle(XCAFDoc_ShapeTool)& st, const Handle(XCAFDoc_ColorTool)& ct, const TDF_Label& label, const TopLoc_Location& loc,
          std::vector<std::string> path, bool colored, Quantity_Color color, std::vector<Part>& out, int depth) {
  if (depth > 64 || out.size() > 100000) return;
  TDF_Label ref = label;
  if (st->IsReference(label)) st->GetReferredShape(label, ref);
  std::string name = label_name(label);
  if (name.empty()) name = label_name(ref);
  TopLoc_Location here = loc * st->GetLocation(label);
  Quantity_Color c;
  if (label_color(ct, label, c) || label_color(ct, ref, c)) {
    colored = true;
    color = c;
  }
  if (st->IsAssembly(ref)) {
    TDF_LabelSequence comps;
    st->GetComponents(ref, comps);
    path.push_back(name);
    for (Standard_Integer i = 1; i <= comps.Length(); ++i) walk(st, ct, comps.Value(i), here, path, colored, color, out, depth + 1);
    return;
  }
  TopoDS_Shape shape = st->GetShape(ref);
  if (shape.IsNull()) return;
  std::vector<TopoDS_Shape> solids;
  for (TopExp_Explorer ex(shape, TopAbs_SOLID); ex.More(); ex.Next()) solids.push_back(ex.Current());
  if (solids.empty()) solids.push_back(shape);
  for (size_t k = 0; k < solids.size(); ++k) {
    Part p{solids[k].Moved(here), name, colored, color, path, {}};
    // A solid of its own inside the part may carry its own name and color.
    TDF_Label sub;
    if (solids.size() > 1 && st->FindSubShape(ref, solids[k], sub)) {
      std::string sn = label_name(sub);
      if (!sn.empty()) p.name = sn;
      Quantity_Color sc;
      if (label_color(ct, sub, sc)) {
        p.colored = true;
        p.color = sc;
      }
    }
    if (solids.size() > 1 && p.name == name && !name.empty()) p.name = name + " (" + std::to_string(k + 1) + ")";
    for (auto& f : face_colors(st, ct, ref, solids[k]))
      if (!p.colored || !f.second.IsEqual(p.color)) p.faces.push_back(f);
    out.push_back(p);
  }
}

}  // namespace

// Reads a STEP file with its product structure: one shape per solid, placed. sk_last_meta() then holds one line
// per shape: name TAB color ("r g b" in sRGB 0..1, or "-") TAB the assemblies it sits in, separated by 0x1F, TAB the
// faces with their own colour ("face r g b", separated by 0x1E).
int sk_read_step_doc(const char* path, SkShape*** out, size_t* n) {
  return guard([&] {
    g_meta.clear();
    Handle(XCAFApp_Application) app = XCAFApp_Application::GetApplication();
    Handle(TDocStd_Document) doc;
    app->NewDocument("MDTV-XCAF", doc);
    STEPCAFControl_Reader reader;
    reader.SetColorMode(true);
    reader.SetNameMode(true);
    reader.SetLayerMode(false);
    if (!read_step_file(reader.ChangeReader(), path)) {
      app->Close(doc);
      return fail("could not read STEP file");
    }
    Handle(SkProgress) progress = new SkProgress();
    if (!reader.Transfer(doc, progress->Start()) || stop_now()) {
      app->Close(doc);
      return fail(stop_now() ? "import canceled" : "STEP transfer failed");
    }
    Handle(XCAFDoc_ShapeTool) st = XCAFDoc_DocumentTool::ShapeTool(doc->Main());
    Handle(XCAFDoc_ColorTool) ct = XCAFDoc_DocumentTool::ColorTool(doc->Main());
    TDF_LabelSequence roots;
    st->GetFreeShapes(roots);
    std::vector<Part> parts;
    for (Standard_Integer i = 1; i <= roots.Length(); ++i) walk(st, ct, roots.Value(i), TopLoc_Location(), {}, false, Quantity_Color(), parts, 0);
    app->Close(doc);
    if (parts.empty()) return fail("STEP file has no shapes");
    auto arr = new SkShape*[parts.size()];
    std::string meta;
    for (size_t i = 0; i < parts.size(); ++i) {
      arr[i] = new SkShape{unwound(parts[i].shape)};
      meta += parts[i].name;
      meta += '\t';
      if (parts[i].colored) {
        Standard_Real r, g, b;
        parts[i].color.Values(r, g, b, Quantity_TOC_sRGB);
        meta += std::to_string(r) + " " + std::to_string(g) + " " + std::to_string(b);
      } else {
        meta += "-";
      }
      meta += '\t';
      for (size_t k = 0; k < parts[i].path.size(); ++k) {
        if (k) meta += '\x1f';
        meta += parts[i].path[k];
      }
      meta += '\t';
      for (size_t k = 0; k < parts[i].faces.size(); ++k) {
        Standard_Real r, g, b;
        parts[i].faces[k].second.Values(r, g, b, Quantity_TOC_sRGB);
        if (k) meta += '\x1e';
        meta += std::to_string(parts[i].faces[k].first) + " " + std::to_string(r) + " " + std::to_string(g) + " " + std::to_string(b);
      }
      meta += '\n';
    }
    g_meta = meta;
    *out = arr;
    *n = parts.size();
    return 0;
  });
}

// Writes shapes as named, colored parts (names as UTF-8; colors sRGB, a NaN red = none), each inside the nested
// assemblies its path names (0x1F between them; empty = at the top), with its faces painted their own colours
// (`face_counts[i]` entries of face index, r, g, b in `faces`, part after part). schema as sk_write_step_schema.
int sk_write_step_doc(const SkShape* const* shapes, const char* const* names, const double* rgb, const char* const* paths,
                      const size_t* face_counts, const double* faces, size_t n, const char* path, int schema) {
  return guard([&] {
    Handle(XCAFApp_Application) app = XCAFApp_Application::GetApplication();
    Handle(TDocStd_Document) doc;
    app->NewDocument("MDTV-XCAF", doc);
    Handle(XCAFDoc_ShapeTool) st = XCAFDoc_DocumentTool::ShapeTool(doc->Main());
    Handle(XCAFDoc_ColorTool) ct = XCAFDoc_DocumentTool::ColorTool(doc->Main());
    std::vector<std::pair<std::string, TDF_Label>> assemblies;
    auto assembly = [&](const std::string& key, const std::string& name, const TDF_Label& parent) {
      for (auto& a : assemblies) if (a.first == key) return a.second;
      TDF_Label l = st->NewShape();
      TDataStd_Name::Set(l, TCollection_ExtendedString(name.c_str(), Standard_True));
      if (!parent.IsNull()) st->AddComponent(parent, l, TopLoc_Location());
      assemblies.push_back({key, l});
      return l;
    };
    // Parts in assemblies that are placements of one shape share its definition in the file, each with its own place.
    // At the top a part can't have a place without an assembly around it, so there it gets a shape of its own; so does
    // a part with painted faces (the paint is its alone).
    struct Definition { TopoDS_Shape shape; double rgb[3]; TDF_Label label; };
    std::map<const void*, std::vector<Definition>> definitions;
    for (size_t i = 0; i < n; ++i) {
      TopoDS_Shape shape = shapes[i]->shape;
      const TopLoc_Location place = shape.Location();
      const bool painted = face_counts && faces && face_counts[i] > 0;
      const bool nested = paths && paths[i] && paths[i][0];
      const bool colored = rgb && rgb[3 * i] == rgb[3 * i];
      TopLoc_Location at;
      TDF_Label l;
      bool known = false;
      if (nested && !painted) {
        at = place;
        shape.Location(TopLoc_Location());
        auto& made = definitions[shape.TShape().get()];
        for (auto& d : made) {
          bool same = d.shape.IsEqual(shape) && (d.rgb[0] == d.rgb[0]) == colored;
          for (int k = 0; same && colored && k < 3; ++k) same = d.rgb[k] == rgb[3 * i + k];
          if (same) { l = d.label; known = true; break; }
        }
        if (!known) {
          // Another colour of a shape that is in the file already: its own definition.
          TopoDS_Shape own = made.empty() ? shape : BRepBuilderAPI_Copy(shape, Standard_True, Standard_False).Shape();
          l = st->AddShape(step_ready(own), false);
          const double none = std::numeric_limits<double>::quiet_NaN();
          made.push_back({shape, {colored ? rgb[3 * i] : none, colored ? rgb[3 * i + 1] : none, colored ? rgb[3 * i + 2] : none}, l});
        }
      } else {
        if (!place.IsIdentity()) {
          shape.Location(TopLoc_Location());
          shape = BRepBuilderAPI_Transform(shape, place.Transformation(), Standard_True).Shape();
        } else {
          shape = BRepBuilderAPI_Copy(shape, Standard_True, Standard_False).Shape();
        }
        shape = step_ready(shape);
        l = st->AddShape(shape, false);
      }
      if (!known && names && names[i]) TDataStd_Name::Set(l, TCollection_ExtendedString(names[i], Standard_True));
      if (!known && colored) ct->SetColor(l, Quantity_Color(rgb[3 * i], rgb[3 * i + 1], rgb[3 * i + 2], Quantity_TOC_sRGB), XCAFDoc_ColorGen);
      if (painted) {
        TopTools_IndexedMapOfShape map;
        TopExp::MapShapes(shape, TopAbs_FACE, map);
        for (size_t k = 0; k < face_counts[i]; ++k, faces += 4) {
          int at = int(faces[0]) + 1;
          if (!(faces[0] >= 0) || at > map.Extent()) continue;
          TDF_Label fl = st->AddSubShape(l, map(at));
          if (!fl.IsNull()) ct->SetColor(fl, Quantity_Color(faces[1], faces[2], faces[3], Quantity_TOC_sRGB), XCAFDoc_ColorSurf);
        }
      }
      std::string p = paths && paths[i] ? paths[i] : "";
      if (p.empty()) continue;
      TDF_Label parent;
      std::string key;
      size_t start = 0;
      while (start <= p.size()) {
        size_t end = p.find('\x1f', start);
        if (end == std::string::npos) end = p.size();
        std::string name = p.substr(start, end - start);
        key += '\x1f' + name;
        parent = assembly(key, name, parent);
        start = end + 1;
      }
      TDF_Label comp = st->AddComponent(parent, l, at);
      if (names && names[i]) TDataStd_Name::Set(comp, TCollection_ExtendedString(names[i], Standard_True));
    }
    st->UpdateAssemblies();
    DESTEP_Parameters params;
    params.InitFromStatic();
    params.WriteSchema = schema == 1 ? DESTEP_Parameters::WriteMode_StepSchema_AP203
                       : schema == 3 ? DESTEP_Parameters::WriteMode_StepSchema_AP242DIS
                                     : DESTEP_Parameters::WriteMode_StepSchema_AP214IS;
    STEPCAFControl_Writer writer;
    writer.SetColorMode(true);
    writer.SetNameMode(true);
    bool ok = writer.Transfer(doc, params, STEPControl_AsIs);
    app->Close(doc);
    if (!ok) return fail("STEP transfer failed");
    if (writer.Write(path) != IFSelect_RetDone) return fail("could not write STEP file");
    return 0;
  });
}

int sk_write_iges(const SkShape* const* shapes, size_t n, const char* path) {
  return guard([&] {
    IGESControl_Writer writer("MM", 1);
    for (size_t i = 0; i < n; ++i) {
      if (!writer.AddShape(shapes[i]->shape)) return fail("IGES transfer failed");
    }
    writer.ComputeModel();
    if (!writer.Write(path)) return fail("could not write IGES file");
    return 0;
  });
}

// Reads an IGES file. Solids come out one by one; loose faces are sewn and made solid where they close.
int sk_read_iges(const char* path, SkShape*** out, size_t* n) {
  return guard([&] {
    IGESControl_Reader reader;
    if (reader.ReadFile(path) != IFSelect_RetDone) return fail("could not read IGES file");
    reader.TransferRoots();
    TopoDS_Shape root = reader.OneShape();
    if (root.IsNull()) return fail("IGES file has no shapes");
    std::vector<TopoDS_Shape> parts;
    for (TopExp_Explorer ex(root, TopAbs_SOLID); ex.More(); ex.Next()) parts.push_back(ex.Current());
    if (parts.empty()) {
      BRepBuilderAPI_Sewing sew(1e-3);
      sew.Add(root);
      sew.Perform();
      TopoDS_Shape sewn = sew.SewedShape();
      for (TopExp_Explorer ex(sewn, TopAbs_SHELL); ex.More(); ex.Next()) {
        TopoDS_Shell shell = TopoDS::Shell(ex.Current());
        if (BRep_Tool::IsClosed(shell)) {
          ShapeFix_Solid fix;
          fix.Init(BRepBuilderAPI_MakeSolid(shell).Solid());
          fix.Perform();
          parts.push_back(fix.Solid());
        } else {
          parts.push_back(shell);
        }
      }
      if (parts.empty()) parts.push_back(sewn);
    }
    auto arr = new SkShape*[parts.size()];
    for (size_t i = 0; i < parts.size(); ++i) arr[i] = new SkShape{parts[i]};
    *out = arr;
    *n = parts.size();
    return 0;
  });
}

// A shape from triangles (welded positions, 3 indices each): one planar face per triangle sharing edges, made a
// solid when the mesh is closed, else left a shell.
int sk_from_mesh(const double* xyz, size_t nverts, const uint32_t* idx, size_t ntris, SkShape** out) {
  return guard([&] {
    if (nverts < 3 || ntris < 1) return fail("empty mesh");
    Handle(Poly_Triangulation) tri = new Poly_Triangulation(int(nverts), int(ntris), false);
    for (size_t i = 0; i < nverts; ++i) tri->SetNode(int(i) + 1, gp_Pnt(xyz[3 * i], xyz[3 * i + 1], xyz[3 * i + 2]));
    for (size_t t = 0; t < ntris; ++t) {
      uint32_t a = idx[3 * t], b = idx[3 * t + 1], c = idx[3 * t + 2];
      if (a >= nverts || b >= nverts || c >= nverts) return fail("mesh index out of range");
      tri->SetTriangle(int(t) + 1, Poly_Triangle(int(a) + 1, int(b) + 1, int(c) + 1));
    }
    BRepBuilderAPI_MakeShapeOnMesh make(tri);
    make.Build();
    if (!make.IsDone()) return fail("could not build faces from the mesh");
    TopoDS_Shape shape = make.Shape();
    TopoDS_Shape result = shape;
    TopExp_Explorer ex(shape, TopAbs_SHELL);
    if (ex.More()) {
      TopoDS_Shell shell = TopoDS::Shell(ex.Current());
      if (BRep_Tool::IsClosed(shell)) {
        ShapeFix_Solid fix;
        fix.Init(BRepBuilderAPI_MakeSolid(shell).Solid());
        fix.Perform();
        result = fix.Solid();
      } else {
        result = shell;
      }
    }
    *out = new SkShape{result};
    return 0;
  });
}

void sk_shape_array_free(SkShape** arr) { delete[] arr; }

}  // extern "C"

namespace {

bool face_at(const TopoDS_Shape& s, uint32_t index, TopoDS_Face& out) {
  TopTools_IndexedMapOfShape faces;
  TopExp::MapShapes(s, TopAbs_FACE, faces);
  if (index >= uint32_t(faces.Extent())) return false;
  out = TopoDS::Face(faces(int(index) + 1));
  return true;
}

// Outward normal and centre of a planar face.
bool plane_of(const TopoDS_Face& f, gp_Pnt& origin, gp_Dir& normal) {
  BRepAdaptor_Surface surf(f);
  if (surf.GetType() != GeomAbs_Plane) {
    // A non-uniform scale leaves flat faces as B-spline surfaces; they still count as planes.
    Handle(Geom_Surface) g = BRep_Tool::Surface(f);
    if (g.IsNull() || !GeomLib_IsPlanarSurface(g, 1e-7).IsPlanar()) return false;
  }
  GProp_GProps props;
  BRepGProp::SurfaceProperties(f, props);
  origin = props.CentreOfMass();
  BRepGProp_Face gf(f);
  double u0, u1, v0, v1;
  gf.Bounds(u0, u1, v0, v1);
  gp_Pnt p;
  gp_Vec n;
  gf.Normal((u0 + u1) / 2, (v0 + v1) / 2, p, n);  // already flipped for face orientation
  if (n.Magnitude() <= 0.0) return false;
  normal = gp_Dir(n);
  return true;
}

}  // namespace

extern "C" {

// Planar face: writes centre + outward normal, returns 0. Non-planar: returns 1.
bool face_level(const TopoDS_Face& f, gp_Dir& n, double& h);

// The volume by the fixed Gauss rule (fast; what the offset check compares).
int sk_volume(const SkShape* s, double* volume) {
  return guard([&] {
    *volume = volume_of(s->shape);
    return 0;
  });
}

// A face lying on an analytic plane: its outward normal and level along it (n · a point of the plane). *found = 0
// for any other face (a flattened B-spline face too).
int sk_face_level(const SkShape* s, uint32_t face, double* normal, double* level, int* found) {
  return guard([&] {
    *found = 0;
    TopoDS_Face f;
    if (!face_at(s->shape, face, f)) return fail("no such face");
    gp_Dir n;
    double h;
    if (!face_level(f, n, h)) return 0;
    normal[0] = n.X(); normal[1] = n.Y(); normal[2] = n.Z();
    *level = h;
    *found = 1;
    return 0;
  });
}

int sk_face_plane(const SkShape* s, uint32_t face, double* origin, double* normal) {
  return guard([&] {
    TopoDS_Face f;
    if (!face_at(s->shape, face, f)) return fail("no such face");
    gp_Pnt o;
    gp_Dir n;
    if (!plane_of(f, o, n)) return fail("face is not planar");
    origin[0] = o.X(); origin[1] = o.Y(); origin[2] = o.Z();
    normal[0] = n.X(); normal[1] = n.Y(); normal[2] = n.Z();
    return 0;
  });
}

// Pushes/pulls a planar face along its normal: positive adds material, negative removes it.
int sk_extrude_face(const SkShape* s, uint32_t face, double distance, SkShape** out) {
  return guard([&] {
    TopoDS_Face f;
    if (!face_at(s->shape, face, f)) return fail("no such face");
    gp_Pnt o;
    gp_Dir n;
    if (!plane_of(f, o, n)) return fail("only planar faces can be extruded yet");
    if (distance == 0.0) return fail("extrude distance is zero");
    BRepPrimAPI_MakePrism prism(f, gp_Vec(n) * distance);
    prism.Build();
    if (!prism.IsDone()) return fail("extrude failed");
    TopoDS_Shape r;
    if (distance > 0) {
      BRepAlgoAPI_Fuse op(s->shape, prism.Shape());
      if (!op.IsDone() || op.HasErrors()) return fail("extrude union failed");
      r = merged_result(op);
    } else {
      BRepAlgoAPI_Cut op(s->shape, prism.Shape());
      if (!op.IsDone() || op.HasErrors()) return fail("extrude cut failed");
      r = merged_result(op);
    }
    return put(out, r);
  });
}

int sk_fillet_edges(const SkShape* s, const uint32_t* ids, size_t n, double radius, SkShape** out) {
  return guard([&] {
    TopTools_IndexedMapOfShape edges;
    TopExp::MapShapes(s->shape, TopAbs_EDGE, edges);
    BRepFilletAPI_MakeFillet mk(s->shape);
    for (size_t i = 0; i < n; ++i) {
      if (ids[i] >= uint32_t(edges.Extent())) return fail("no such edge");
      mk.Add(radius, TopoDS::Edge(edges(int(ids[i]) + 1)));
    }
    mk.Build();
    if (!mk.IsDone()) return fail("fillet failed (radius too large?)");
    return put_checked(out, mk.Shape(), s->shape, "fillet failed (radius too large?)", true);
  });
}

// A fillet whose radius runs from r1 at each edge's start to r2 at its end.
int sk_fillet_edges_var(const SkShape* s, const uint32_t* ids, size_t n, double r1, double r2, SkShape** out) {
  return guard([&] {
    TopTools_IndexedMapOfShape edges;
    TopExp::MapShapes(s->shape, TopAbs_EDGE, edges);
    BRepFilletAPI_MakeFillet mk(s->shape);
    for (size_t i = 0; i < n; ++i) {
      if (ids[i] >= uint32_t(edges.Extent())) return fail("no such edge");
      mk.Add(r1, r2, TopoDS::Edge(edges(int(ids[i]) + 1)));
    }
    mk.Build();
    if (!mk.IsDone()) return fail("variable fillet failed (radius too large?)");
    return put_checked(out, mk.Shape(), s->shape, "variable fillet failed (radius too large?)", true);
  });
}

// The shapes in OCCT's binary form, after a line saying which OCCT: another one's isn't read.
static std::string pack_header() { return std::string("OCCT ") + OCC_VERSION_COMPLETE + "\n"; }

int sk_pack(const SkShape* const* shapes, size_t n, void (*sink)(void*, const uint8_t*, size_t), void* to) {
  return guard([&] {
    TopoDS_Compound all;
    BRep_Builder b;
    b.MakeCompound(all);
    for (size_t i = 0; i < n; ++i) b.Add(all, shapes[i]->shape);
    std::ostringstream os(std::ios::binary);
    os << pack_header();
    BinTools::Write(all, os, Standard_False, Standard_False, BinTools_FormatVersion_CURRENT);
    if (!os) return fail("the shapes couldn't be written");
    const std::string s = os.str();
    sink(to, reinterpret_cast<const uint8_t*>(s.data()), s.size());
    return 0;
  });
}

int sk_unpack(const uint8_t* data, size_t len, SkShape*** out, size_t* count) {
  return guard([&] {
    *out = nullptr;
    *count = 0;
    const std::string header = pack_header();
    if (len < header.size() || std::memcmp(data, header.data(), header.size()) != 0) return fail("written by another version");
    std::istringstream is(std::string(reinterpret_cast<const char*>(data) + header.size(), len - header.size()), std::ios::binary);
    TopoDS_Shape all;
    BinTools::Read(all, is);
    if (all.IsNull() || all.ShapeType() != TopAbs_COMPOUND) return fail("no shapes in it");
    std::vector<TopoDS_Shape> found;
    for (TopoDS_Iterator it(all); it.More(); it.Next()) found.push_back(it.Value());
    auto arr = std::make_unique<SkShape*[]>(found.size());
    for (size_t i = 0; i < found.size(); ++i) arr[i] = new SkShape{found[i]};
    *count = found.size();
    *out = arr.release();
    return 0;
  });
}

// The shape moved by `m` (a rotation and a shift, row by row), its geometry shared. One motion, not a chain of them.
int sk_placed(const SkShape* s, const double* m, SkShape** out) {
  return guard([&] {
    gp_Trsf t;
    const gp_Mat r(m[0], m[1], m[2], m[4], m[5], m[6], m[8], m[9], m[10]);
    const gp_XYZ by(m[3], m[7], m[11]);
    if (r.Value(1, 1) == 1.0 && r.Value(2, 2) == 1.0 && r.Value(3, 3) == 1.0) {
      t.SetTranslation(gp_Vec(by));
    } else {
      t.SetRotation(gp_Quaternion(r));
      t.SetTranslationPart(gp_Vec(by));
    }
    gp_Trsf all = t * s->shape.Location().Transformation();
    return put(out, s->shape.Located(TopLoc_Location(all)));
  });
}

// What the shape's geometry is (shared by its `sk_placed` copies) and where this one is.
int sk_place_of(const SkShape* s, uint64_t* which, double* m) {
  return guard([&] {
    if (s->shape.IsNull()) return fail("no shape");
    *which = uint64_t(reinterpret_cast<uintptr_t>(s->shape.TShape().get())) ^ uint64_t(s->shape.Orientation());
    const gp_Trsf t = s->shape.Location().Transformation();
    for (int r = 0; r < 3; ++r)
      for (int c = 0; c < 4; ++c) m[r * 4 + c] = t.Value(r + 1, c + 1);
    return 0;
  });
}

int sk_translate(const SkShape* s, double dx, double dy, double dz, SkShape** out) {
  return guard([&] {
    gp_Trsf t;
    t.SetTranslation(gp_Vec(dx, dy, dz));
    BRepBuilderAPI_Transform tr(s->shape, t, Standard_True);
    if (!tr.IsDone()) return fail("move failed");
    return put(out, tr.Shape());
  });
}

// The shape in OCCT's own text form (BRepTools), into sk_last_meta(); read back by sk_read_brep_text.
int sk_write_brep_text(const SkShape* s) {
  return guard([&] {
    std::ostringstream os;
    BRepTools::Write(s->shape, os);
    g_meta = os.str();
    return 0;
  });
}

// An empty compound: the stand-in shape of a mesh body, which keeps its triangles instead of exact faces.
int sk_empty(SkShape** out) {
  return guard([&] {
    TopoDS_Compound c;
    BRep_Builder b;
    b.MakeCompound(c);
    return put(out, c);
  });
}

int sk_read_brep_text(const char* text, SkShape** out) {
  return guard([&] {
    std::istringstream is{std::string(text)};
    TopoDS_Shape shape;
    BRep_Builder b;
    BRepTools::Read(shape, is, b);
    if (shape.IsNull()) return fail("no shape in the text");
    return put(out, shape);
  });
}

int sk_face_count(const SkShape* s, uint32_t* n) {
  return guard([&] {
    TopTools_IndexedMapOfShape faces;
    TopExp::MapShapes(s->shape, TopAbs_FACE, faces);
    *n = uint32_t(faces.Extent());
    return 0;
  });
}

}  // extern "C"

namespace {

bool polygon_face(const double* xyz, size_t n, TopoDS_Face& out) {
  if (n < 3) return false;
  BRepBuilderAPI_MakePolygon poly;
  for (size_t i = 0; i < n; ++i) poly.Add(gp_Pnt(xyz[3 * i], xyz[3 * i + 1], xyz[3 * i + 2]));
  poly.Close();
  if (!poly.IsDone()) return false;
  BRepBuilderAPI_MakeFace face(poly.Wire(), Standard_True);
  if (!face.IsDone()) return false;
  out = face.Face();
  return true;
}

int revolve_face(const TopoDS_Face& face, const double* axis, double angle, SkShape** out) {
  gp_Vec dir(axis[3], axis[4], axis[5]);
  if (dir.Magnitude() <= 0.0) return fail("revolve axis has no direction");
  gp_Ax1 ax(gp_Pnt(axis[0], axis[1], axis[2]), gp_Dir(dir));
  BRepPrimAPI_MakeRevol mk(face, ax, angle, Standard_True);
  mk.Build();
  if (!mk.IsDone()) return fail("revolve failed (does the profile cross the axis?)");
  return put(out, mk.Shape());
}

// Round faces that bulge outwards with a radius no bigger than `wall` (fillets, rounded corners): offset inwards by
// the wall they'd turn inside out, which is where OCCT's shell gives up. Cylinders, tori (by their tube) and spheres.
std::vector<TopoDS_Face> tight_convex_faces(const TopoDS_Shape& shape, double wall) {
  std::vector<TopoDS_Face> found;
  for (TopExp_Explorer ex(shape, TopAbs_FACE); ex.More(); ex.Next()) {
    TopoDS_Face f = TopoDS::Face(ex.Current());
    BRepAdaptor_Surface sf(f);
    double u = (sf.FirstUParameter() + sf.LastUParameter()) / 2.0, v = (sf.FirstVParameter() + sf.LastVParameter()) / 2.0;
    if (!std::isfinite(u) || !std::isfinite(v)) continue;
    BRepGProp_Face gf(f);
    gp_Pnt p;
    gp_Vec n;
    gf.Normal(u, v, p, n);  // flipped for the face's orientation: points out of the material
    if (n.Magnitude() <= 1e-12) continue;
    gp_Pnt centre;
    double r;
    switch (sf.GetType()) {
      case GeomAbs_Cylinder: {
        gp_Ax1 ax = sf.Cylinder().Axis();
        gp_Vec d(ax.Location(), p);
        centre = ax.Location().Translated(gp_Vec(ax.Direction()) * d.Dot(gp_Vec(ax.Direction())));
        r = sf.Cylinder().Radius();
        break;
      }
      case GeomAbs_Torus: {
        gp_Torus t = sf.Torus();
        gp_Ax1 ax = t.Axis();
        gp_Vec d(ax.Location(), p);
        gp_Vec radial = d - gp_Vec(ax.Direction()) * d.Dot(gp_Vec(ax.Direction()));
        if (radial.Magnitude() <= 1e-12) continue;
        centre = ax.Location().Translated(radial.Normalized() * t.MajorRadius());
        r = t.MinorRadius();
        break;
      }
      case GeomAbs_Sphere:
        centre = sf.Sphere().Location();
        r = sf.Sphere().Radius();
        break;
      default:
        continue;
    }
    if (r <= wall + 1e-7 && gp_Vec(centre, p).Dot(n) > 0.0) found.push_back(f);
  }
  return found;
}

// The hollow of a shell of a body with only flat faces and no inside corners, whatever meets at its corners (chamfered
// ones have four faces or more, which OCCT's offset can't take apart, #190): what's left of the body a wall inside each
// face that isn't opened. Null for any other body.
TopoDS_Shape hollow_of_flats(const TopoDS_Shape& shape, const TopTools_ListOfShape& open, double thickness) {
  Bnd_Box box;
  BRepBndLib::Add(shape, box);
  if (box.IsVoid()) return TopoDS_Shape();
  const double size = 2.0 * std::sqrt(box.SquareExtent()) + 10.0 * thickness;
  std::vector<gp_Pln> walls;
  for (TopExp_Explorer ex(shape, TopAbs_FACE); ex.More(); ex.Next()) {
    const TopoDS_Face& f = TopoDS::Face(ex.Current());
    BRepAdaptor_Surface sf(f);
    if (sf.GetType() != GeomAbs_Plane) return TopoDS_Shape();
    gp_Dir out = sf.Plane().Axis().Direction();
    if (!sf.Plane().Direct()) out.Reverse();
    if (f.Orientation() == TopAbs_REVERSED) out.Reverse();
    const gp_Pln plane(sf.Plane().Location(), out);
    for (TopExp_Explorer vx(shape, TopAbs_VERTEX); vx.More(); vx.Next())
      if (gp_Vec(plane.Location(), BRep_Tool::Pnt(TopoDS::Vertex(vx.Current()))).Dot(gp_Vec(out)) > 1e-6) return TopoDS_Shape();
    bool opened = false;
    for (TopTools_ListIteratorOfListOfShape it(open); it.More(); it.Next()) opened = opened || it.Value().IsSame(f);
    if (!opened) walls.push_back(plane);
  }
  gp_Pnt lo = box.CornerMin(), hi = box.CornerMax();
  const gp_Pnt middle((lo.XYZ() + hi.XYZ()) / 2.0);
  TopoDS_Shape hollow = shape;
  for (const gp_Pln& w : walls) {
    const gp_Vec out(w.Axis().Direction());
    const gp_Pnt at = middle.Translated(out * (gp_Vec(middle, w.Location()).Dot(out) - thickness));
    gp_Ax2 frame(at, w.Axis().Direction());
    frame.SetLocation(at.Translated(gp_Vec(frame.XDirection()) * -size / 2.0 + gp_Vec(frame.YDirection()) * -size / 2.0));
    BRepAlgoAPI_Cut cut(hollow, BRepPrimAPI_MakeBox(frame, size, size, size).Shape());
    if (!cut.IsDone() || cut.HasErrors()) return TopoDS_Shape();
    hollow = cut.Shape();
    if (!(volume_of(hollow) > 1e-9)) return TopoDS_Shape();
  }
  return hollow;
}

// How near one skin comes to another. OCCT's own answer throws for some pairs of round faces: then from a grid of points on
// each face and the corners. Zero when it can't be told.
double skin_gap(const TopoDS_Shell& inner, const TopoDS_Shell& outer) {
  try {
    BRepExtrema_DistShapeShape gap(inner, outer);
    if (gap.IsDone()) return gap.Value();
  } catch (const Standard_Failure&) {
  }
  double least = Precision::Infinite();
  auto measure = [&](const gp_Pnt& p) {
    BRepExtrema_DistShapeShape gap(BRepBuilderAPI_MakeVertex(p).Vertex(), outer);
    least = gap.IsDone() ? std::min(least, gap.Value()) : 0.0;
  };
  for (TopExp_Explorer ex(inner, TopAbs_VERTEX); ex.More(); ex.Next()) measure(BRep_Tool::Pnt(TopoDS::Vertex(ex.Current())));
  for (TopExp_Explorer ex(inner, TopAbs_FACE); ex.More() && least > 0.0; ex.Next()) {
    const TopoDS_Face& f = TopoDS::Face(ex.Current());
    BRepAdaptor_Surface sf(f);
    BRepTopAdaptor_FClass2d within(f, Precision::PConfusion());
    double u0, u1, v0, v1;
    BRepTools::UVBounds(f, u0, u1, v0, v1);
    for (int i = 1; i < 6; ++i)
      for (int j = 1; j < 6; ++j) {
        const double u = u0 + (u1 - u0) * i / 6, v = v0 + (v1 - v0) * j / 6;
        if (within.Perform(gp_Pnt2d(u, v)) != TopAbs_OUT) measure(sf.Value(u, v));
      }
  }
  return least;
}

// The hollow of a shell whose opened faces run smoothly or bluntly into their neighbours (a filleted or chamfered rim, a
// flat between two round ends): OCCT can't stretch those neighbours past the opening and gives up (#190). So the whole
// skin goes inwards, and the hollow is opened straight out through what's left of each opened face. Flat faces only;
// null when that can't be done or the wall wouldn't be `thickness` everywhere.
TopoDS_Shape hollow_through(const TopoDS_Shape& shape, const TopTools_ListOfShape& open, double thickness, GeomAbs_JoinType join) {
  const TopoDS_Shape flats = hollow_of_flats(shape, open, thickness);
  if (!flats.IsNull()) return flats;
  for (TopTools_ListIteratorOfListOfShape it(open); it.More(); it.Next())
    if (BRepAdaptor_Surface(TopoDS::Face(it.Value())).GetType() != GeomAbs_Plane) return TopoDS_Shape();
  BRepOffsetAPI_MakeOffsetShape off;
  off.PerformByJoin(shape, -thickness, 1.0e-4, BRepOffset_Skin, Standard_False, Standard_False, join);
  if (!off.IsDone()) return TopoDS_Shape();
  TopExp_Explorer skin(off.Shape(), TopAbs_SHELL);
  if (!skin.More()) return TopoDS_Shape();
  const TopoDS_Shell inner = TopoDS::Shell(skin.Current());
  skin.Next();
  if (skin.More()) return TopoDS_Shape();
  BRepBuilderAPI_MakeSolid ms(inner);
  if (!ms.IsDone()) return TopoDS_Shape();
  TopoDS_Solid solid = ms.Solid();
  BRepLib::OrientClosedSolid(solid);
  if (!BRepCheck_Analyzer(solid).IsValid()) return TopoDS_Shape();
  // A skin that turned inside out comes nearer to the outside than the wall.
  const double least = thickness * (1.0 - 1.0e-3);
  for (TopExp_Explorer outer(shape, TopAbs_SHELL); outer.More(); outer.Next())
    if (skin_gap(inner, TopoDS::Shell(outer.Current())) < least) return TopoDS_Shape();
  TopoDS_Shape hollow = solid;
  for (TopTools_ListIteratorOfListOfShape it(open); it.More(); it.Next()) {
    BRepGProp_Face gf(TopoDS::Face(it.Value()));
    double u0, u1, v0, v1;
    gf.Bounds(u0, u1, v0, v1);
    gp_Pnt p;
    gp_Vec n;
    gf.Normal((u0 + u1) / 2.0, (v0 + v1) / 2.0, p, n);
    if (n.Magnitude() <= 1e-12) return TopoDS_Shape();
    n.Normalize();
    bool opened = false;
    const TopTools_ListOfShape made = off.Generated(it.Value());
    for (TopTools_ListIteratorOfListOfShape m(made); m.More(); m.Next()) {
      if (m.Value().ShapeType() != TopAbs_FACE) continue;
      BRepPrimAPI_MakePrism way(m.Value(), n * thickness);
      if (!way.IsDone()) return TopoDS_Shape();
      BRepAlgoAPI_Fuse joined(hollow, way.Shape());
      if (!joined.IsDone() || joined.HasErrors()) return TopoDS_Shape();
      hollow = merged_result(joined);
      opened = true;
    }
    if (!opened) return TopoDS_Shape();
  }
  return hollow;
}

// A shell thicker than some of the body's outside roundings (#122). Inside, a rounding smaller than the wall leaves
// a sharp corner, exactly as if the body had none: so the cavity comes from a copy with those faces taken off (their
// neighbours extended), shelled the plain way, and is cut out of the body as it is. Null when that can't be done.
TopoDS_Shape shell_past_roundings(const TopoDS_Shape& shape, const std::vector<TopoDS_Face>& tight,
                                  const TopTools_ListOfShape& open, double thickness, GeomAbs_JoinType join) {
  if (tight.empty()) return TopoDS_Shape();
  BRepAlgoAPI_Defeaturing df;
  df.SetShape(shape);
  for (const auto& f : tight) df.AddFaceToRemove(f);
  df.SetRunParallel(Standard_False);
  df.SetToFillHistory(Standard_True);
  df.Build();
  if (!df.IsDone() || df.HasErrors() || df.HasWarnings()) return TopoDS_Shape();
  const TopoDS_Shape bare = df.Shape();
  if (!BRepCheck_Analyzer(bare).IsValid()) return TopoDS_Shape();
  TopoDS_Shape cavity;
  if (open.IsEmpty()) {
    BRepOffsetAPI_MakeOffsetShape off;
    off.PerformByJoin(bare, -thickness, 1.0e-4, BRepOffset_Skin, Standard_False, Standard_False, join);
    if (!off.IsDone()) return TopoDS_Shape();
    TopExp_Explorer inner(off.Shape(), TopAbs_SHELL);
    if (!inner.More()) return TopoDS_Shape();
    BRepBuilderAPI_MakeSolid ms(TopoDS::Shell(inner.Current()));
    if (!ms.IsDone()) return TopoDS_Shape();
    TopoDS_Solid solid = ms.Solid();
    BRepLib::OrientClosedSolid(solid);
    cavity = solid;
  } else {
    // The opened faces as they are in the copy (a face that grew is a new face there).
    TopTools_ListOfShape open_bare;
    for (TopTools_ListIteratorOfListOfShape it(open); it.More(); it.Next()) {
      if (df.IsDeleted(it.Value())) return TopoDS_Shape();
      const TopTools_ListOfShape& now = df.Modified(it.Value());
      if (now.IsEmpty()) open_bare.Append(it.Value());
      else
        for (TopTools_ListIteratorOfListOfShape m(now); m.More(); m.Next()) open_bare.Append(m.Value());
    }
    BRepOffsetAPI_MakeThickSolid mk;
    mk.MakeThickSolidByJoin(bare, open_bare, -thickness, 1.0e-4, BRepOffset_Skin, Standard_False, Standard_False, join);
    mk.Build();
    if (!mk.IsDone() || mk.Shape().IsNull()) {
      cavity = hollow_through(bare, open_bare, thickness, join);
      if (cavity.IsNull()) return TopoDS_Shape();
    } else {
      BRepAlgoAPI_Cut hollow(bare, mk.Shape());
      if (!hollow.IsDone() || hollow.HasErrors()) return TopoDS_Shape();
      cavity = hollow.Shape();
    }
  }
  BRepAlgoAPI_Cut cut(shape, cavity);
  if (!cut.IsDone() || cut.HasErrors()) return TopoDS_Shape();
  return merged_result(cut);
}

// Half-space box covering `{ p : dir·p >= level }` across `extent` in the plane and `extent` along `dir`.
TopoDS_Shape halfspace_box(const gp_Dir& dir, double level, const gp_Pnt& anchor, double extent) {
  const gp_Vec nv(dir);
  const gp_Pnt on_plane = anchor.Translated(nv * (level - nv.Dot(gp_Vec(anchor.XYZ()))));
  gp_Dir ref = std::abs(dir.Z()) < 0.9 ? gp::DZ() : gp::DX();
  gp_Dir ux = gp_Dir(nv.Crossed(gp_Vec(ref)));
  gp_Dir vy = gp_Dir(nv.Crossed(gp_Vec(ux)));
  const gp_Pnt corner = on_plane.Translated(gp_Vec(ux) * (-extent) + gp_Vec(vy) * (-extent));
  return BRepPrimAPI_MakeBox(gp_Ax2(corner, dir, ux), 2.0 * extent, 2.0 * extent, extent).Shape();
}

// Fallback shell for mixed-connectivity tubular/lofted bodies (e.g. a circle-to-slot loft or a body containing one,
// #220): finds the two extreme parallel planar ends, offsets the side skin inwards via BRepOffset_MakeSimpleOffset,
// projects its open rims past the ends into a closed cavity solid, clips closed ends back by `thickness`, and cuts the
// cavity out of `shape`. Sets `too_thick` if the wall plainly exceeds the body's thickness.
TopoDS_Shape shell_loft_cavity(const TopoDS_Shape& shape, const TopTools_ListOfShape& open, double thickness, bool& too_thick) {
  Bnd_Box box;
  BRepBndLib::Add(shape, box);
  if (box.IsVoid()) return TopoDS_Shape();
  const double diag = std::sqrt(box.SquareExtent());
  if (!(diag > 1e-6)) return TopoDS_Shape();
  const double tol = 1e-4 * (1.0 + diag);

  // Collect all planar faces with outward normals and plane levels.
  struct Cap {
    TopoDS_Face face;
    gp_Dir n;
    double h;
  };
  std::vector<Cap> planes;
  for (TopExp_Explorer fx(shape, TopAbs_FACE); fx.More(); fx.Next()) {
    const TopoDS_Face f = TopoDS::Face(fx.Current());
    gp_Pnt o;
    gp_Dir n;
    if (!plane_of(f, o, n)) continue;
    const double h = gp_Vec(o.XYZ()).Dot(gp_Vec(n));
    planes.push_back({f, n, h});
  }
  if (planes.size() < 2) return TopoDS_Shape();

  TopTools_MapOfShape open_set;
  for (TopTools_ListIteratorOfListOfShape it(open); it.More(); it.Next()) open_set.Add(it.Value());

  // Find a pair of opposite extreme planar ends along `axis` (preferring an axis matching an opened face).
  gp_Dir axis;
  TopoDS_Face cap_lo, cap_hi;
  double h_lo = 0.0, h_hi = 0.0;
  bool found_ends = false;
  auto try_axis = [&](const gp_Dir& dir) -> bool {
    double vmin = Precision::Infinite(), vmax = -Precision::Infinite();
    for (TopExp_Explorer vx(shape, TopAbs_VERTEX); vx.More(); vx.Next()) {
      const double v = gp_Vec(dir).Dot(gp_Vec(BRep_Tool::Pnt(TopoDS::Vertex(vx.Current())).XYZ()));
      vmin = std::min(vmin, v);
      vmax = std::max(vmax, v);
    }
    if (!(vmax - vmin > 2.0 * thickness + 1e-4)) return false;
    TopoDS_Face lo, hi;
    int lo_n = 0, hi_n = 0;
    for (const Cap& c : planes) {
      if (c.n.Dot(dir) > 1.0 - 1e-5 && std::abs(c.h - vmax) < tol) {
        hi = c.face;
        ++hi_n;
      } else if (c.n.Dot(dir) < -1.0 + 1e-5 && std::abs(-c.h - vmin) < tol) {
        lo = c.face;
        ++lo_n;
      }
    }
    if (lo_n != 1 || hi_n != 1) return false;
    // Every opened face must be one of these two end caps.
    for (TopTools_ListIteratorOfListOfShape it(open); it.More(); it.Next()) {
      if (!it.Value().IsSame(lo) && !it.Value().IsSame(hi)) return false;
    }
    axis = dir;
    cap_lo = lo;
    cap_hi = hi;
    h_lo = vmin;
    h_hi = vmax;
    return true;
  };
  for (const Cap& c : planes) {
    if (!open_set.Contains(c.face)) continue;
    if (try_axis(c.n)) {
      found_ends = true;
      break;
    }
  }
  if (!found_ends && open.IsEmpty()) {
    for (const Cap& c : planes) {
      if (try_axis(c.n)) {
        found_ends = true;
        break;
      }
    }
  }
  if (!found_ends) return TopoDS_Shape();

  // Build the side shell (every face except the two extreme end caps).
  BRepBuilderAPI_Sewing sew(1e-4);
  TopoDS_Compound side_comp;
  BRep_Builder bb;
  bb.MakeCompound(side_comp);
  int side_count = 0;
  TopoDS_Face sample_face;
  for (TopExp_Explorer ex(shape, TopAbs_FACE); ex.More(); ex.Next()) {
    const TopoDS_Face f = TopoDS::Face(ex.Current());
    if (f.IsSame(cap_lo) || f.IsSame(cap_hi)) continue;
    sew.Add(f);
    bb.Add(side_comp, f);
    if (side_count == 0) sample_face = f;
    ++side_count;
  }
  if (side_count == 0) return TopoDS_Shape();

  // Wall-fit pre-check: offsetting each side face's midpoint inward by `thickness` must stay inside `shape` and
  // remain at least ~0.75 * thickness away from every side wall (instantly catches walls thicker than the part!).
  for (TopExp_Explorer ex(side_comp, TopAbs_FACE); ex.More(); ex.Next()) {
    const TopoDS_Face f = TopoDS::Face(ex.Current());
    double u0, u1, v0, v1;
    BRepTools::UVBounds(f, u0, u1, v0, v1);
    BRepGProp_Face gf(f);
    gp_Pnt mid;
    gp_Vec nv;
    gf.Normal(0.5 * (u0 + u1), 0.5 * (v0 + v1), mid, nv);
    if (nv.Magnitude() <= 1e-12) continue;
    const gp_Pnt inner_pt = mid.Translated(gp_Vec(gp_Dir(nv)) * (-thickness));
    BRepClass3d_SolidClassifier cls(shape, inner_pt, 1e-5);
    if (cls.State() != TopAbs_IN) {
      too_thick = true;
      return TopoDS_Shape();
    }
    BRepExtrema_DistShapeShape dist(BRepBuilderAPI_MakeVertex(inner_pt).Vertex(), side_comp);
    if (!dist.IsDone() || dist.Value() < thickness * 0.75) {
      too_thick = true;
      return TopoDS_Shape();
    }
  }

  sew.Perform();
  TopoDS_Shape side_skin = sew.SewedShape();
  if (side_skin.IsNull()) return TopoDS_Shape();

  double signed_off = -thickness;
  for (TopExp_Explorer ex(side_skin, TopAbs_FACE); ex.More(); ex.Next()) {
    const TopoDS_Face f = TopoDS::Face(ex.Current());
    if (f.IsSame(sample_face)) {
      if (f.Orientation() != sample_face.Orientation()) signed_off = thickness;
      break;
    }
  }

  BRepOffset_MakeSimpleOffset simple(side_skin, signed_off);
  simple.SetTolerance(1e-4);
  simple.SetBuildSolidFlag(Standard_False);
  simple.Perform();
  if (!simple.IsDone() || simple.GetResultShape().IsNull()) return TopoDS_Shape();
  TopoDS_Shape inner_skin = simple.GetResultShape();
  BRepLib::BuildCurves3d(inner_skin, 1e-5);

  // Extract the two closed free-boundary rim loops of `inner_skin`.
  ShapeAnalysis_FreeBounds fb(inner_skin, 1e-3, Standard_False, Standard_True);
  TopoDS_Compound closed_wires = fb.GetClosedWires();
  std::vector<TopoDS_Wire> rims;
  for (TopExp_Explorer wx(closed_wires, TopAbs_WIRE); wx.More(); wx.Next()) rims.push_back(TopoDS::Wire(wx.Current()));
  if (rims.size() != 2) return TopoDS_Shape();

  // Average coordinate along `axis` for each rim to pair with `h_lo` and `h_hi`.
  auto rim_level = [&](const TopoDS_Wire& w) {
    double sum = 0.0;
    int cnt = 0;
    for (TopExp_Explorer vx(w, TopAbs_VERTEX); vx.More(); vx.Next()) {
      sum += gp_Vec(axis).Dot(gp_Vec(BRep_Tool::Pnt(TopoDS::Vertex(vx.Current())).XYZ()));
      ++cnt;
    }
    return cnt > 0 ? sum / cnt : 0.0;
  };
  if (rim_level(rims[0]) > rim_level(rims[1])) std::swap(rims[0], rims[1]);

  // Also ensure the rim skirts extend past every vertex of `inner_skin` AND past `h_lo` / `h_hi`.
  double in_min = h_lo, in_max = h_hi;
  for (TopExp_Explorer vx(inner_skin, TopAbs_VERTEX); vx.More(); vx.Next()) {
    const double v = gp_Vec(axis).Dot(gp_Vec(BRep_Tool::Pnt(TopoDS::Vertex(vx.Current())).XYZ()));
    in_min = std::min(in_min, v);
    in_max = std::max(in_max, v);
  }
  const double margin = std::max(2.0 * thickness + 2.0, 0.05 * diag);
  const double cap_z[2] = {in_min - margin, in_max + margin};
  gp_Pnt lo_b = box.CornerMin(), hi_b = box.CornerMax();
  const gp_Pnt center((lo_b.XYZ() + hi_b.XYZ()) * 0.5);

  // Sew `inner_skin` + two projected skirts + two flat caps into a watertight cavity solid.
  BRepBuilderAPI_Sewing cavity_sew(1e-3);
  for (TopExp_Explorer fx(inner_skin, TopAbs_FACE); fx.More(); fx.Next()) cavity_sew.Add(fx.Current());

  for (int end = 0; end < 2; ++end) {
    const gp_Pnt on_cap = center.Translated(gp_Vec(axis) * (cap_z[end] - gp_Vec(axis).Dot(gp_Vec(center.XYZ()))));
    Handle(Geom_Plane) cap_pln = new Geom_Plane(on_cap, axis);
    BRepBuilderAPI_MakeWire cap_wire;
    for (BRepTools_WireExplorer ex(rims[end]); ex.More(); ex.Next()) {
      const TopoDS_Edge e = ex.Current();
      if (BRep_Tool::Degenerated(e)) continue;
      double t0 = 0.0, t1 = 0.0;
      Handle(Geom_Curve) c3 = BRep_Tool::Curve(e, t0, t1);
      if (c3.IsNull()) return TopoDS_Shape();
      Handle(Geom_Curve) proj = GeomProjLib::ProjectOnPlane(c3, cap_pln, axis, Standard_True);
      if (proj.IsNull()) return TopoDS_Shape();
      BRepBuilderAPI_MakeEdge me(proj, t0, t1);
      if (!me.IsDone()) return TopoDS_Shape();
      TopoDS_Edge e_cap = me.Edge();
      if (e.Orientation() == TopAbs_REVERSED) e_cap.Reverse();
      cap_wire.Add(e_cap);
      if (!cap_wire.IsDone()) return TopoDS_Shape();
      TopoDS_Face skirt = BRepFill::Face(e, e_cap);
      if (skirt.IsNull()) return TopoDS_Shape();
      cavity_sew.Add(skirt);
    }
    if (!cap_wire.IsDone()) return TopoDS_Shape();
    BRepBuilderAPI_MakeFace cap_face(cap_pln->Pln(), cap_wire.Wire(), Standard_True);
    if (!cap_face.IsDone()) return TopoDS_Shape();
    cavity_sew.Add(cap_face.Face());
  }
  cavity_sew.Perform();
  TopExp_Explorer shx(cavity_sew.SewedShape(), TopAbs_SHELL);
  if (!shx.More()) return TopoDS_Shape();
  BRepBuilderAPI_MakeSolid ms(TopoDS::Shell(shx.Current()));
  if (!ms.IsDone()) return TopoDS_Shape();
  TopoDS_Solid cavity_solid = ms.Solid();
  BRepLib::OrientClosedSolid(cavity_solid);
  if (!BRepCheck_Analyzer(cavity_solid).IsValid()) {
    ShapeFix_Solid fix(cavity_solid);
    fix.Perform();
    if (!BRepCheck_Analyzer(fix.Shape()).IsValid()) return TopoDS_Shape();
    TopExp_Explorer fsx(fix.Shape(), TopAbs_SOLID);
    if (!fsx.More()) return TopoDS_Shape();
    cavity_solid = TopoDS::Solid(fsx.Current());
  }

  // Clip any CLOSED end cap back by `thickness` so closed walls have exact thickness `thickness`.
  TopoDS_Shape cavity = cavity_solid;
  const double extent = 2.0 * diag + 10.0 * thickness;
  if (!open_set.Contains(cap_lo)) {
    BRepAlgoAPI_Common clip(cavity, halfspace_box(axis, h_lo + thickness, center, extent));
    if (stop_now() || !clip.IsDone() || clip.HasErrors()) return TopoDS_Shape();
    cavity = clip.Shape();
  }
  if (!open_set.Contains(cap_hi)) {
    const gp_Dir neg_axis(-axis.X(), -axis.Y(), -axis.Z());
    BRepAlgoAPI_Common clip(cavity, halfspace_box(neg_axis, -(h_hi - thickness), center, extent));
    if (stop_now() || !clip.IsDone() || clip.HasErrors()) return TopoDS_Shape();
    cavity = clip.Shape();
  }
  if (!(volume_of(cavity) > 1e-9)) return TopoDS_Shape();

  BRepAlgoAPI_Cut cut(shape, cavity);
  if (stop_now() || !cut.IsDone() || cut.HasErrors()) return TopoDS_Shape();
  TopoDS_Shape res = merged_result(cut);
  if (!BRepCheck_Analyzer(res).IsValid()) {
    TopoDS_Shape raw = cut.Shape();
    if (BRepCheck_Analyzer(raw).IsValid()) {
      res = raw;
    } else {
      ShapeFix_Shape fix(raw);
      fix.Perform();
      res = fix.Shape();
      if (!BRepCheck_Analyzer(res).IsValid()) BRepLib::SameParameter(res, 1e-5, Standard_True);
    }
  }
  const double before = volume_of(shape);
  const double after = volume_of(res);
  if (!(after > 1e-9 && after < before * (1.0 - 1e-4))) return TopoDS_Shape();
  return res;
}

}  // namespace

extern "C" {

// Hollows a solid, opening the given faces; thickness grows inwards. `round`: walls meeting at an inside corner are
// joined by a rounded wall (arcs) instead of meeting sharp (faces extended to their intersection).
int sk_shell(const SkShape* s, const uint32_t* faces, size_t n, double thickness, int round, SkShape** out) {
  return guard([&] {
    // A shell always takes material out; OCCT sometimes "succeeds" by handing the body back as it was.
    const double before = volume_of(s->shape);
    auto accept = [&](const TopoDS_Shape& r) {
      if (r.IsNull() || !(volume_of(r) < before * (1.0 - 1e-7))) return fail("shell failed (wall too thick?)");
      return put_checked(out, r, s->shape, "shell failed (wall too thick?)");
    };
    TopTools_IndexedMapOfShape map;
    TopExp::MapShapes(s->shape, TopAbs_FACE, map);
    TopTools_ListOfShape open;
    for (size_t i = 0; i < n; ++i) {
      if (faces[i] >= uint32_t(map.Extent())) return fail("no such face");
      open.Append(map(int(faces[i]) + 1));
    }
    const GeomAbs_JoinType join = round ? GeomAbs_Arc : GeomAbs_Intersection;
    // Outside roundings tighter than the wall turn inside out when offset, and OCCT's shell then fails or, worse,
    // returns a wrong but valid-looking cavity: those bodies go the defeatured way first.
    const std::vector<TopoDS_Face> tight = tight_convex_faces(s->shape, thickness);
    if (!tight.empty()) {
      try {
        if (accept(shell_past_roundings(s->shape, tight, open, thickness, join)) == 0) return 0;
      } catch (const Standard_Failure&) {
        // The plain way below.
      }
    }
    // An edge that bends inwards along one stretch and outwards along another, as a loft from a circle to a slot has
    // (#220): OCCT can't offset it by any distance.
    bool mixed = false;
    try {
      if (n == 0) {
        // Nothing to open: a closed hollow, the outer skin plus the skin offset inwards as a void.
        TopExp_Explorer outer(s->shape, TopAbs_SHELL);
        if (!outer.More()) return fail("shell needs a solid");
        BRepOffsetAPI_MakeOffsetShape off;
        off.PerformByJoin(s->shape, -thickness, 1.0e-4, BRepOffset_Skin, Standard_False, Standard_False, join);
        TopExp_Explorer inner;
        if (off.IsDone()) inner.Init(off.Shape(), TopAbs_SHELL);
        mixed = off.MakeOffset().Error() == BRepOffset_MixedConnectivity;
        if (inner.More()) {
          BRepBuilderAPI_MakeSolid ms(TopoDS::Shell(outer.Current()));
          ms.Add(TopoDS::Shell(inner.Current().Reversed()));
          if (ms.IsDone()) {
            TopoDS_Solid solid = ms.Solid();
            BRepLib::OrientClosedSolid(solid);
            if (accept(solid) == 0) return 0;
          }
        }
      } else {
        BRepOffsetAPI_MakeThickSolid mk;
        mk.MakeThickSolidByJoin(s->shape, open, -thickness, 1.0e-4, BRepOffset_Skin, Standard_False, Standard_False, join);
        mk.Build();
        if (mk.IsDone() && accept(mk.Shape()) == 0) return 0;
        mixed = mk.MakeOffset().Error() == BRepOffset_MixedConnectivity;
      }
    } catch (const Standard_Failure&) {
      // Through the opened faces below.
    }
    const TopoDS_Shape hollow = hollow_through(s->shape, open, thickness, join);
    if (!hollow.IsNull()) {
      BRepAlgoAPI_Cut cut(s->shape, hollow);
      if (cut.IsDone() && !cut.HasErrors() && accept(merged_result(cut)) == 0) return 0;
    }
    bool too_thick = false;
    try {
      const TopoDS_Shape lofted = shell_loft_cavity(s->shape, open, thickness, too_thick);
      if (!lofted.IsNull() && accept(lofted) == 0) return 0;
    } catch (const Standard_Failure&) {
    }
    return fail(mixed && !too_thick ? "shell failed (mixed edges)" : "shell failed (wall too thick?)");
  });
}

int sk_chamfer_edges(const SkShape* s, const uint32_t* ids, size_t n, double distance, SkShape** out) {
  return guard([&] {
    TopTools_IndexedMapOfShape edges;
    TopExp::MapShapes(s->shape, TopAbs_EDGE, edges);
    BRepFilletAPI_MakeChamfer mk(s->shape);
    for (size_t i = 0; i < n; ++i) {
      if (ids[i] >= uint32_t(edges.Extent())) return fail("no such edge");
      mk.Add(distance, TopoDS::Edge(edges(int(ids[i]) + 1)));
    }
    mk.Build();
    if (!mk.IsDone()) return fail("chamfer failed (distance too large?)");
    return put_checked(out, mk.Shape(), s->shape, "chamfer failed (distance too large?)", true);
  });
}

// A chamfer of two distances: `d1` along `face` where the edge borders it (face < 0, or an edge that doesn't: its
// first face), `d2` along the other.
int sk_chamfer_edges2(const SkShape* s, const uint32_t* ids, size_t n, double d1, double d2, int32_t face, SkShape** out) {
  return guard([&] {
    TopoDS_Face on;
    if (face >= 0 && !face_at(s->shape, uint32_t(face), on)) return fail("no such face");
    TopTools_IndexedMapOfShape edges;
    TopExp::MapShapes(s->shape, TopAbs_EDGE, edges);
    TopTools_IndexedDataMapOfShapeListOfShape edge_to_faces;
    TopExp::MapShapesAndAncestors(s->shape, TopAbs_EDGE, TopAbs_FACE, edge_to_faces);
    BRepFilletAPI_MakeChamfer mk(s->shape);
    for (size_t i = 0; i < n; ++i) {
      if (ids[i] >= uint32_t(edges.Extent())) return fail("no such edge");
      const TopoDS_Edge& e = TopoDS::Edge(edges(int(ids[i]) + 1));
      const TopTools_ListOfShape& faces = edge_to_faces.FindFromKey(e);
      if (faces.IsEmpty()) return fail("that edge has no face");
      TopoDS_Face first = TopoDS::Face(faces.First());
      for (TopTools_ListIteratorOfListOfShape it(faces); it.More(); it.Next())
        if (!on.IsNull() && it.Value().IsSame(on)) first = TopoDS::Face(it.Value());
      mk.Add(d1, d2, e, first);
    }
    mk.Build();
    if (!mk.IsDone()) return fail("chamfer failed (distance too large?)");
    return put_checked(out, mk.Shape(), s->shape, "chamfer failed (distance too large?)", true);
  });
}

// axis: origin xyz + direction xyz. angle in radians.
int sk_revolve_polygon(const double* xyz, size_t n, const double* axis, double angle, SkShape** out) {
  return guard([&] {
    TopoDS_Face face;
    if (!polygon_face(xyz, n, face)) return fail("profile is not a flat polygon");
    return revolve_face(face, axis, angle, out);
  });
}

int sk_revolve_circle(double cx, double cy, double cz, double nx, double ny, double nz, double r, const double* axis, double angle, SkShape** out) {
  return guard([&] {
    gp_Vec nv(nx, ny, nz);
    if (nv.Magnitude() <= 0.0 || r <= 0.0) return fail("bad circle");
    gp_Circ circ(gp_Ax2(gp_Pnt(cx, cy, cz), gp_Dir(nv)), r);
    TopoDS_Wire wire = BRepBuilderAPI_MakeWire(BRepBuilderAPI_MakeEdge(circ));
    BRepBuilderAPI_MakeFace face(wire, Standard_True);
    if (!face.IsDone()) return fail("circle face failed");
    return revolve_face(face.Face(), axis, angle, out);
  });
}

int sk_rotate(const SkShape* s, const double* axis, double angle, SkShape** out) {
  return guard([&] {
    gp_Vec dir(axis[3], axis[4], axis[5]);
    if (dir.Magnitude() <= 0.0) return fail("rotation axis has no direction");
    gp_Trsf t;
    t.SetRotation(gp_Ax1(gp_Pnt(axis[0], axis[1], axis[2]), gp_Dir(dir)), angle);
    BRepBuilderAPI_Transform tr(s->shape, t, Standard_True);
    if (!tr.IsDone()) return fail("rotate failed");
    return put(out, tr.Shape());
  });
}

int sk_mirror(const SkShape* s, double ox, double oy, double oz, double nx, double ny, double nz, SkShape** out) {
  return guard([&] {
    gp_Vec n(nx, ny, nz);
    if (n.Magnitude() <= 0.0) return fail("mirror plane has no normal");
    gp_Trsf t;
    t.SetMirror(gp_Ax2(gp_Pnt(ox, oy, oz), gp_Dir(n)));
    BRepBuilderAPI_Transform tr(s->shape, t, Standard_True);
    if (!tr.IsDone()) return fail("mirror failed");
    return put(out, tr.Shape());
  });
}

}  // extern "C"

namespace {

// One encoded planar curve → an edge. Advances `off` past its data; `ok` is false for degenerate curves.
// Returns false for an unknown kind. kinds: 0 line (a, b: 6 doubles), 1 circle (center, radius: 4),
// 2 three-point arc (a, mid, b: 9), 3 ellipse (center, major dir, ra, rb: 8), 4 spline (count, xyz…),
// 5 control-point spline (count, xyz…: a clamped B-spline of degree min(3, count-1) with uniform knots), 6 B-spline
// (pole count, degree, knot count, xyz…, every knot).
bool curve_edge(int kind, const double* data, size_t& off, const gp_Dir& nd, const gp_Dir& xd, TopoDS_Edge& e, bool& ok) {
  const double* d = data + off;
  ok = false;
  if (kind == 0) {
    gp_Pnt a(d[0], d[1], d[2]), b(d[3], d[4], d[5]);
    off += 6;
    if (a.Distance(b) > 1e-9) {
      BRepBuilderAPI_MakeEdge mk(a, b);
      ok = mk.IsDone();
      if (ok) e = mk.Edge();
    }
  } else if (kind == 1) {
    gp_Pnt c(d[0], d[1], d[2]);
    double r = d[3];
    off += 4;
    if (r > 1e-9) {
      BRepBuilderAPI_MakeEdge mk(gp_Circ(gp_Ax2(c, nd, xd), r));
      ok = mk.IsDone();
      if (ok) e = mk.Edge();
    }
  } else if (kind == 2) {
    gp_Pnt a(d[0], d[1], d[2]), m(d[3], d[4], d[5]), b(d[6], d[7], d[8]);
    off += 9;
    GC_MakeArcOfCircle arc(a, m, b);
    if (arc.IsDone()) {
      BRepBuilderAPI_MakeEdge mk(arc.Value());
      ok = mk.IsDone();
      if (ok) e = mk.Edge();
    }
  } else if (kind == 3) {
    gp_Pnt c(d[0], d[1], d[2]);
    gp_Vec major(d[3], d[4], d[5]);
    double ra = d[6], rb = d[7];
    off += 8;
    if (ra >= rb && rb > 1e-9 && major.Magnitude() > 0.0) {
      BRepBuilderAPI_MakeEdge mk(gp_Elips(gp_Ax2(c, nd, gp_Dir(major)), ra, rb));
      ok = mk.IsDone();
      if (ok) e = mk.Edge();
    }
  } else if (kind == 4) {
    size_t m = size_t(d[0]);
    off += 1 + 3 * m;
    if (m >= 2 && m <= 1000) {
      Handle(TColgp_HArray1OfPnt) pts = new TColgp_HArray1OfPnt(1, int(m));
      for (size_t k = 0; k < m; ++k) pts->SetValue(int(k) + 1, gp_Pnt(d[1 + 3 * k], d[2 + 3 * k], d[3 + 3 * k]));
      GeomAPI_Interpolate interp(pts, Standard_False, 1e-7);
      interp.Perform();
      if (interp.IsDone()) {
        BRepBuilderAPI_MakeEdge mk(interp.Curve());
        ok = mk.IsDone();
        if (ok) e = mk.Edge();
      }
    }
  } else if (kind == 6) {
    // A B-spline given whole: pole count, degree, knot count, poles, every knot (ends repeated).
    size_t m = size_t(d[0]), deg = size_t(d[1]), nk = size_t(d[2]);
    off += 3 + 3 * m + nk;
    if (m >= 2 && m <= 1000 && deg >= 1 && deg <= 3 && deg < m && nk == m + deg + 1) {
      TColgp_Array1OfPnt poles(1, int(m));
      for (size_t k = 0; k < m; ++k) poles.SetValue(int(k) + 1, gp_Pnt(d[3 + 3 * k], d[4 + 3 * k], d[5 + 3 * k]));
      const double* ks = d + 3 + 3 * m;
      std::vector<double> uk;
      std::vector<int> um;
      for (size_t k = 0; k < nk; ++k) {
        if (!uk.empty() && ks[k] == uk.back()) um.back() += 1;
        else if (uk.empty() || ks[k] > uk.back()) { uk.push_back(ks[k]); um.push_back(1); }
        else return true;
      }
      TColStd_Array1OfReal knots(1, int(uk.size()));
      TColStd_Array1OfInteger mults(1, int(uk.size()));
      for (size_t k = 0; k < uk.size(); ++k) {
        knots.SetValue(int(k) + 1, uk[k]);
        mults.SetValue(int(k) + 1, um[k]);
      }
      Handle(Geom_BSplineCurve) curve = new Geom_BSplineCurve(poles, knots, mults, int(deg));
      BRepBuilderAPI_MakeEdge mk(curve);
      ok = mk.IsDone();
      if (ok) e = mk.Edge();
    }
  } else if (kind == 5) {
    size_t m = size_t(d[0]);
    off += 1 + 3 * m;
    if (m >= 2 && m <= 1000) {
      int deg = int(m) - 1 < 3 ? int(m) - 1 : 3;
      int nk = int(m) - deg + 1;
      TColgp_Array1OfPnt poles(1, int(m));
      for (size_t k = 0; k < m; ++k) poles.SetValue(int(k) + 1, gp_Pnt(d[1 + 3 * k], d[2 + 3 * k], d[3 + 3 * k]));
      TColStd_Array1OfReal knots(1, nk);
      TColStd_Array1OfInteger mults(1, nk);
      for (int k = 1; k <= nk; ++k) {
        knots.SetValue(k, double(k - 1));
        mults.SetValue(k, (k == 1 || k == nk) ? deg + 1 : 1);
      }
      Handle(Geom_BSplineCurve) curve = new Geom_BSplineCurve(poles, knots, mults, deg);
      BRepBuilderAPI_MakeEdge mk(curve);
      ok = mk.IsDone();
      if (ok) e = mk.Edge();
    }
  } else {
    return false;
  }
  return true;
}

bool plane_dirs(const double* plane, gp_Dir& nd, gp_Dir& xd) {
  gp_Vec xv(plane[3], plane[4], plane[5]);
  gp_Vec yv(plane[6], plane[7], plane[8]);
  gp_Vec nv = xv.Crossed(yv);
  if (xv.Magnitude() <= 0.0 || nv.Magnitude() <= 0.0) return false;
  xd = gp_Dir(xv);
  nd = gp_Dir(nv);
  return true;
}

}  // namespace

extern "C" {

// The closed areas a set of planar curves encloses, as faces (one per cell, holes included), the way a
// sketch splits into regions. plane: origin, x axis, y axis (9 doubles). Curves are encoded as in curve_edge.
// A region without the curves that lie inside it (a line from its outline to a hole, or one that ends inside it): the
// splitter keeps them as internal edges, which would extrude to a wall of no thickness inside the solid.
static TopoDS_Face drop_inner_edges(const TopoDS_Face& f) {
  auto inner = [](const TopoDS_Shape& e) {
    return e.Orientation() == TopAbs_INTERNAL || e.Orientation() == TopAbs_EXTERNAL;
  };
  bool any = false;
  for (TopExp_Explorer ex(f, TopAbs_EDGE); ex.More() && !any; ex.Next()) any = inner(ex.Current());
  if (!any) return f;
  BRep_Builder b;
  TopoDS_Face r = TopoDS::Face(f.EmptyCopied());
  for (TopoDS_Iterator w(f, Standard_False); w.More(); w.Next()) {
    TopoDS_Wire nw;
    b.MakeWire(nw);
    bool kept = false;
    for (TopoDS_Iterator e(w.Value(), Standard_False); e.More(); e.Next()) {
      if (inner(e.Value())) continue;
      b.Add(nw, e.Value());
      kept = true;
    }
    if (!kept) continue;
    nw.Closed(w.Value().Closed());
    nw.Orientation(w.Value().Orientation());
    b.Add(r, nw);
  }
  return BRepCheck_Analyzer(r).IsValid() ? r : f;
}

int sk_planar_regions(const double* plane, const int* kinds, const double* data, size_t n, SkShape*** out, size_t* count) {
  return guard([&] {
    *out = nullptr;
    *count = 0;
    gp_Pnt origin(plane[0], plane[1], plane[2]);
    gp_Vec xv(plane[3], plane[4], plane[5]);
    gp_Vec yv(plane[6], plane[7], plane[8]);
    gp_Vec nv = xv.Crossed(yv);
    if (xv.Magnitude() <= 0.0 || nv.Magnitude() <= 0.0) return fail("bad sketch plane");
    gp_Dir xd(xv), nd(nv);
    gp_Ax3 ax(origin, nd, xd);
    gp_Pln pln(ax);

    TopTools_ListOfShape tools;
    Bnd_Box box;
    size_t off = 0;
    for (size_t i = 0; i < n; ++i) {
      TopoDS_Edge e;
      bool ok = false;
      if (!curve_edge(kinds[i], data, off, nd, xd, e, ok)) return fail("unknown curve kind");
      if (ok) {
        tools.Append(e);
        BRepBndLib::Add(e, box);
      }
    }
    if (tools.IsEmpty() || box.IsVoid()) return 0;

    // A face bigger than everything, split by the curves; cells touching its border are "outside".
    double xmin, ymin, zmin, xmax, ymax, zmax;
    box.Get(xmin, ymin, zmin, xmax, ymax, zmax);
    double umin = 1e300, umax = -1e300, vmin = 1e300, vmax = -1e300;
    for (int i = 0; i < 8; ++i) {
      gp_Pnt c(i & 1 ? xmax : xmin, i & 2 ? ymax : ymin, i & 4 ? zmax : zmin);
      double u, v;
      ElSLib::Parameters(pln, c, u, v);
      umin = std::min(umin, u); umax = std::max(umax, u);
      vmin = std::min(vmin, v); vmax = std::max(vmax, v);
    }
    double pad = std::max(umax - umin, vmax - vmin) * 0.25 + 1.0;
    umin -= pad; umax += pad; vmin -= pad; vmax += pad;
    BRepBuilderAPI_MakeFace big(pln, umin, umax, vmin, vmax);
    if (!big.IsDone()) return fail("could not build the sketch plane");

    BRepAlgoAPI_Splitter split;
    TopTools_ListOfShape args;
    args.Append(big.Face());
    split.SetArguments(args);
    split.SetTools(tools);
    split.Build();
    if (!split.IsDone() || split.HasErrors()) return fail("could not split the sketch into regions");

    std::vector<TopoDS_Shape> cells;
    const double eps = pad * 1e-3;
    for (TopExp_Explorer ex(split.Shape(), TopAbs_FACE); ex.More(); ex.Next()) {
      const TopoDS_Face& f = TopoDS::Face(ex.Current());
      double u0, u1, v0, v1;
      BRepTools::UVBounds(f, u0, u1, v0, v1);
      bool outer = u0 <= umin + eps || u1 >= umax - eps || v0 <= vmin + eps || v1 >= vmax - eps;
      if (!outer) cells.push_back(drop_inner_edges(f));
    }
    if (cells.empty()) return 0;
    auto arr = new SkShape*[cells.size()];
    for (size_t i = 0; i < cells.size(); ++i) arr[i] = new SkShape{cells[i]};
    *out = arr;
    *count = cells.size();
    return 0;
  });
}

// Flat faces with their straight runs joined into one edge each, and faces on one plane that share an edge merged:
// what extrudes with one side face per run and no wall between touching regions. The faces as given when the merge
// isn't valid.
int sk_unify_faces(const SkShape* const* faces, size_t n, SkShape*** out, size_t* count) {
  return guard([&] {
    *out = nullptr;
    *count = 0;
    if (n == 0) return 0;
    TopoDS_Compound all;
    BRep_Builder builder;
    builder.MakeCompound(all);
    for (size_t i = 0; i < n; ++i) builder.Add(all, faces[i]->shape);
    std::vector<TopoDS_Shape> result;
    ShapeUpgrade_UnifySameDomain unify(all, Standard_True, Standard_True, Standard_False);
    // Pieces a solved sketch leaves off line by noise (~1e-8 rad) still count as one run; 1e-6 rad bends a 10 mm
    // edge by 1e-5 mm, under the sketch's join tolerance.
    unify.SetAngularTolerance(1e-6);
    unify.Build();
    const TopoDS_Shape merged = unify.Shape();
    if (!merged.IsNull() && BRepCheck_Analyzer(merged).IsValid()) {
      for (TopExp_Explorer ex(merged, TopAbs_FACE); ex.More(); ex.Next()) result.push_back(ex.Current());
    }
    if (result.empty()) {
      for (size_t i = 0; i < n; ++i) result.push_back(faces[i]->shape);
    }
    auto arr = new SkShape*[result.size()];
    for (size_t i = 0; i < result.size(); ++i) arr[i] = new SkShape{result[i]};
    *out = arr;
    *count = result.size();
    return 0;
  });
}

// Extrudes any planar face along a vector.
int sk_prism(const SkShape* face, double dx, double dy, double dz, SkShape** out) {
  return guard([&] {
    gp_Vec v(dx, dy, dz);
    if (v.Magnitude() <= 0.0) return fail("extrude distance is zero");
    BRepPrimAPI_MakePrism mk(face->shape, v);
    mk.Build();
    if (!mk.IsDone()) return fail("extrude failed");
    return put(out, mk.Shape());
  });
}

// A solid between `rails` curves (a closed ring of them), each through `n` points at the parameters `at` with the given
// derivatives there: straight (ruled) walls from each curve to the next, flat ends. The walls are cut at every
// `piece` points (0: whole), where they stay smooth: many small surfaces, which booleans handle far better than one. A plain OCCT verb: the curves are worked out in Rust.
int sk_ruled_rails(const double* pts, const double* derivs, const double* at, size_t rails, size_t n, size_t piece,
                   SkShape** out) {
  return guard([&] {
    if (rails < 3 || rails > 64 || n < 2 || n > 100000) return fail("the rails don't fit");
    BRepBuilderAPI_Sewing sew(1e-6);
    const size_t step = piece == 0 ? n - 1 : piece;
    for (size_t from = 0; from + 1 < n; from += step) {
      const size_t to = std::min(from + step, n - 1);
      const int m = int(to - from + 1);
      std::vector<Handle(Geom_BSplineCurve)> curves;
      for (size_t r = 0; r < rails; ++r) {
        Handle(TColgp_HArray1OfPnt) p = new TColgp_HArray1OfPnt(1, m);
        Handle(TColStd_HArray1OfReal) u = new TColStd_HArray1OfReal(1, m);
        TColgp_Array1OfVec t(1, m);
        Handle(TColStd_HArray1OfBoolean) use = new TColStd_HArray1OfBoolean(1, m);
        for (int k = 0; k < m; ++k) {
          const double* q = pts + 3 * (r * n + from + size_t(k));
          const double* d = derivs + 3 * (r * n + from + size_t(k));
          p->SetValue(k + 1, gp_Pnt(q[0], q[1], q[2]));
          t.SetValue(k + 1, gp_Vec(d[0], d[1], d[2]));
          use->SetValue(k + 1, Standard_True);
          u->SetValue(k + 1, at[from + size_t(k)]);
        }
        GeomAPI_Interpolate interp(p, u, Standard_False, 1e-9);
        interp.Load(t, use, Standard_False);
        interp.Perform();
        if (!interp.IsDone()) return fail("the path couldn't be made");
        curves.push_back(interp.Curve());
      }
      for (size_t r = 0; r < rails; ++r) {
        const Handle(Geom_BSplineCurve)& c0 = curves[r];
        const Handle(Geom_BSplineCurve)& c1 = curves[(r + 1) % rails];
        if (c0->NbPoles() != c1->NbPoles() || c0->NbKnots() != c1->NbKnots()) return fail("the rails don't match");
        TColgp_Array2OfPnt poles(1, c0->NbPoles(), 1, 2);
        for (int k = 1; k <= c0->NbPoles(); ++k) {
          poles.SetValue(k, 1, c0->Pole(k));
          poles.SetValue(k, 2, c1->Pole(k));
        }
        TColStd_Array1OfReal uk(1, c0->NbKnots()), vk(1, 2);
        TColStd_Array1OfInteger um(1, c0->NbKnots()), vm(1, 2);
        c0->Knots(uk);
        c0->Multiplicities(um);
        vk.SetValue(1, 0.0);
        vk.SetValue(2, 1.0);
        vm.SetValue(1, 2);
        vm.SetValue(2, 2);
        Handle(Geom_BSplineSurface) wall = new Geom_BSplineSurface(poles, uk, vk, um, vm, c0->Degree(), 1);
        BRepBuilderAPI_MakeFace f(wall, 1e-7);
        if (!f.IsDone()) return fail("a wall couldn't be made");
        sew.Add(f.Face());
      }
    }
    for (size_t k : {size_t(0), n - 1}) {
      BRepBuilderAPI_MakePolygon poly;
      for (size_t r = 0; r < rails; ++r) {
        const double* q = pts + 3 * (r * n + k);
        poly.Add(gp_Pnt(q[0], q[1], q[2]));
      }
      poly.Close();
      if (!poly.IsDone()) return fail("an end couldn't be made");
      BRepBuilderAPI_MakeFace f(poly.Wire(), Standard_True);
      if (!f.IsDone()) return fail("an end couldn't be made");
      sew.Add(f.Face());
    }
    sew.Perform();
    TopExp_Explorer shell(sew.SewedShape(), TopAbs_SHELL);
    if (!shell.More()) return fail("the walls don't join");
    TopoDS_Solid solid = BRepBuilderAPI_MakeSolid(TopoDS::Shell(shell.Current()));
    if (!BRepLib::OrientClosedSolid(solid)) return fail("the walls don't close");
    BRepCheck_Analyzer check(solid);
    if (!check.IsValid()) return fail("the walls made an invalid solid");
    return put(out, solid);
  });
}

int sk_revolve_shape(const SkShape* face, const double* axis, double angle, SkShape** out) {
  return guard([&] {
    gp_Vec dir(axis[3], axis[4], axis[5]);
    if (dir.Magnitude() <= 0.0) return fail("revolve axis has no direction");
    BRepPrimAPI_MakeRevol mk(face->shape, gp_Ax1(gp_Pnt(axis[0], axis[1], axis[2]), gp_Dir(dir)), angle, Standard_True);
    mk.Build();
    if (!mk.IsDone()) return fail("revolve failed (does the profile cross the axis?)");
    return put(out, mk.Shape());
  });
}

// Sweeps a face along the smooth curve through `pts` (x,y,z each) with the given `tangents` there, the face carried
// by the curve's Frenet frame. A plain OCCT verb: the curve and every check are worked out by the caller in Rust.
int sk_pipe_through(const SkShape* face, const double* pts, const double* tangents, size_t n, SkShape** out) {
  return guard([&] {
    if (n < 2 || n > 100000) return fail("the path needs 2 to 100000 points");
    TopExp_Explorer fx(face->shape, TopAbs_FACE);
    if (!fx.More()) return fail("the profile isn't a face");
    Handle(TColgp_HArray1OfPnt) p = new TColgp_HArray1OfPnt(1, int(n));
    TColgp_Array1OfVec t(1, int(n));
    Handle(TColStd_HArray1OfBoolean) use = new TColStd_HArray1OfBoolean(1, int(n));
    for (size_t k = 0; k < n; ++k) {
      p->SetValue(int(k) + 1, gp_Pnt(pts[3 * k], pts[3 * k + 1], pts[3 * k + 2]));
      t.SetValue(int(k) + 1, gp_Vec(tangents[3 * k], tangents[3 * k + 1], tangents[3 * k + 2]));
      use->SetValue(int(k) + 1, Standard_True);
    }
    GeomAPI_Interpolate interp(p, Standard_False, 1e-9);
    interp.Load(t, use, Standard_True);
    interp.Perform();
    if (!interp.IsDone()) return fail("the path couldn't be made");
    const TopoDS_Wire spine = BRepBuilderAPI_MakeWire(BRepBuilderAPI_MakeEdge(interp.Curve()));
    BRepOffsetAPI_MakePipe mk(spine, TopoDS::Face(fx.Current()), GeomFill_IsFrenet, Standard_False);
    mk.Build();
    if (!mk.IsDone()) return fail("sweep failed");
    BRepCheck_Analyzer check(mk.Shape());
    if (!check.IsValid()) return fail("sweep made an invalid solid");
    return put(out, mk.Shape());
  });
}

}  // extern "C"

namespace {

// kind: 0 the whole shape, 1 a face, 2 an edge (index in TopExp map order).
bool sub_shape(const TopoDS_Shape& s, int kind, uint32_t index, TopoDS_Shape& out) {
  if (kind == 0) {
    out = s;
    return true;
  }
  TopTools_IndexedMapOfShape map;
  TopExp::MapShapes(s, kind == 1 ? TopAbs_FACE : TopAbs_EDGE, map);
  if (index >= uint32_t(map.Extent())) return false;
  out = map(int(index) + 1);
  return true;
}

}  // namespace

extern "C" {

// Size of a face (area) or an edge (length), and its center.
int sk_sub_measure(const SkShape* s, int kind, uint32_t index, double* value, double* center) {
  return guard([&] {
    TopoDS_Shape sub;
    if (!sub_shape(s->shape, kind, index, sub)) return fail("no such face or edge");
    GProp_GProps p;
    if (kind == 1) {
      BRepGProp::SurfaceProperties(sub, p);
    } else if (kind == 2) {
      BRepGProp::LinearProperties(sub, p);
    } else {
      BRepGProp::VolumeProperties(sub, p);
    }
    *value = p.Mass();
    gp_Pnt c = p.CentreOfMass();
    center[0] = c.X(); center[1] = c.Y(); center[2] = c.Z();
    return 0;
  });
}

// Shortest distance between two (sub-)shapes, with the closest points.
int sk_distance(const SkShape* a, int ka, uint32_t ia, const SkShape* b, int kb, uint32_t ib, double* d, double* pa, double* pb) {
  return guard([&] {
    TopoDS_Shape sa, sb;
    if (!sub_shape(a->shape, ka, ia, sa) || !sub_shape(b->shape, kb, ib, sb)) return fail("no such face or edge");
    BRepExtrema_DistShapeShape dist(sa, sb);
    if (!dist.IsDone() || dist.NbSolution() < 1) return fail("could not measure the distance");
    *d = dist.Value();
    gp_Pnt p1 = dist.PointOnShape1(1), p2 = dist.PointOnShape2(1);
    pa[0] = p1.X(); pa[1] = p1.Y(); pa[2] = p1.Z();
    pb[0] = p2.X(); pb[1] = p2.Y(); pb[2] = p2.Z();
    return 0;
  });
}

namespace {

// A stretch (non-uniform scale). Every curve and surface becomes a B-spline over its own parameters (exactly when it
// is one already or a Bezier, else approximated within 1e-6 mm over the face's or edge's range), and the B-spline's
// control points move by the map. An affine map moves each point of a B-spline to the image of that point at the
// same parameter, so the face curves (pcurves) and vertex parameters stay valid as they are. OCCT's own GTransform
// runs NurbsConvert first, and that reads a null curve on seam edges of filleted or already stretched cylinders
// (a hard crash, which try/catch can't stop), so it isn't used.
class StretchNurbs : public BRepTools_Modification {
public:
  StretchNurbs(const gp_GTrsf& g, double grow) : g_(g), grow_(grow) {}

  Standard_Boolean NewSurface(const TopoDS_Face& F, Handle(Geom_Surface)& S, TopLoc_Location& L, Standard_Real& Tol,
                              Standard_Boolean& RevWires, Standard_Boolean& RevFace) override {
    TopLoc_Location loc;
    Handle(Geom_Surface) s = BRep_Tool::Surface(F, loc);
    if (s.IsNull()) return Standard_False;
    double err = 0.0;
    Handle(Geom_BSplineSurface) b = as_bspline(s, F, err);
    if (b.IsNull()) {
      failed_ = true;
      return Standard_False;
    }
    if (!loc.IsIdentity()) b->Transform(loc.Transformation());
    for (int i = 1; i <= b->NbUPoles(); ++i)
      for (int j = 1; j <= b->NbVPoles(); ++j) b->SetPole(i, j, map(b->Pole(i, j)));
    S = b;
    L = TopLoc_Location();
    Tol = std::max(BRep_Tool::Tolerance(F), err) * grow_;
    RevWires = Standard_False;
    RevFace = Standard_False;
    return Standard_True;
  }

  Standard_Boolean NewCurve(const TopoDS_Edge& E, Handle(Geom_Curve)& C, TopLoc_Location& L, Standard_Real& Tol) override {
    TopLoc_Location loc;
    Standard_Real f, l;
    Handle(Geom_Curve) c = BRep_Tool::Curve(E, loc, f, l);
    double err = 0.0;
    L = TopLoc_Location();
    if (c.IsNull()) {
      C.Nullify();
      Tol = BRep_Tool::Tolerance(E) * grow_;
      return Standard_True;
    }
    Handle(Geom_BSplineCurve) b = as_bspline(c, f, l, err);
    if (b.IsNull()) {
      failed_ = true;
      return Standard_False;
    }
    if (!loc.IsIdentity()) b->Transform(loc.Transformation());
    for (int i = 1; i <= b->NbPoles(); ++i) b->SetPole(i, map(b->Pole(i)));
    C = b;
    Tol = std::max(BRep_Tool::Tolerance(E), err) * grow_;
    return Standard_True;
  }

  Standard_Boolean NewPoint(const TopoDS_Vertex& V, gp_Pnt& P, Standard_Real& Tol) override {
    P = map(BRep_Tool::Pnt(V));
    Tol = BRep_Tool::Tolerance(V) * grow_ + 1e-6;
    return Standard_True;
  }

  Standard_Boolean NewCurve2d(const TopoDS_Edge& E, const TopoDS_Face& F, const TopoDS_Edge&, const TopoDS_Face&,
                              Handle(Geom2d_Curve)& C, Standard_Real& Tol) override {
    Standard_Real f, l;
    Handle(Geom2d_Curve) c = BRep_Tool::CurveOnSurface(E, F, f, l);
    if (c.IsNull()) return Standard_False;
    C = Handle(Geom2d_Curve)::DownCast(c->Copy());
    Tol = BRep_Tool::Tolerance(E) * grow_ + 1e-6;
    return Standard_True;
  }

  Standard_Boolean NewParameter(const TopoDS_Vertex& V, const TopoDS_Edge& E, Standard_Real& P, Standard_Real& Tol) override {
    P = BRep_Tool::Parameter(V, E);
    Tol = BRep_Tool::Tolerance(V) * grow_ + 1e-6;
    return Standard_True;
  }

  GeomAbs_Shape Continuity(const TopoDS_Edge& E, const TopoDS_Face& F1, const TopoDS_Face& F2, const TopoDS_Edge&,
                           const TopoDS_Face&, const TopoDS_Face&) override {
    return BRep_Tool::Continuity(E, F1, F2);
  }

  bool failed() const { return failed_; }

  DEFINE_STANDARD_RTTI_INLINE(StretchNurbs, BRepTools_Modification)

private:
  static constexpr double kTol = 1e-6;

  // A B-spline with the same parameters as `s` over the face (a copy when it is one, or a Bezier); null when
  // the approximation fails. `err` is how far it may stray.
  static Handle(Geom_BSplineSurface) as_bspline(Handle(Geom_Surface) s, const TopoDS_Face& F, double& err) {
    Handle(Geom_Surface) base = s;
    while (auto t = Handle(Geom_RectangularTrimmedSurface)::DownCast(base)) base = t->BasisSurface();
    if (base->IsKind(STANDARD_TYPE(Geom_BSplineSurface)) || base->IsKind(STANDARD_TYPE(Geom_BezierSurface)))
      return GeomConvert::SurfaceToBSplineSurface(Handle(Geom_Surface)::DownCast(base->Copy()));
    Standard_Real u1, u2, v1, v2;
    BRepTools::UVBounds(F, u1, u2, v1, v2);
    if (!(u2 > u1) || !(v2 > v1)) return Handle(Geom_BSplineSurface)();
    // A little room past the face, but not past where the surface ends (a sphere's poles).
    Standard_Real a1, a2, b1, b2;
    base->Bounds(a1, a2, b1, b2);
    const double du = (u2 - u1) * 0.02 + 1e-7, dv = (v2 - v1) * 0.02 + 1e-7;
    u1 -= du; u2 += du; v1 -= dv; v2 += dv;
    if (!base->IsUPeriodic()) { u1 = std::max(u1, a1); u2 = std::min(u2, a2); }
    if (!base->IsVPeriodic()) { v1 = std::max(v1, b1); v2 = std::min(v2, b2); }
    // An adaptor, not a trimmed surface: trimming a periodic surface moves its range into [0, period).
    Handle(GeomAdaptor_Surface) range = new GeomAdaptor_Surface(base, u1, u2, v1, v2);
    GeomConvert_ApproxSurface ap(range, kTol, GeomAbs_C1, GeomAbs_C1, 9, 9, 200, 1);
    if (!ap.HasResult()) return Handle(Geom_BSplineSurface)();
    err = ap.MaxError();
    if (!(err < 1e-3)) return Handle(Geom_BSplineSurface)();
    return ap.Surface();
  }

  // The same for an edge's curve over [f, l].
  static Handle(Geom_BSplineCurve) as_bspline(Handle(Geom_Curve) c, double f, double l, double& err) {
    while (auto t = Handle(Geom_TrimmedCurve)::DownCast(c)) c = t->BasisCurve();
    if (auto b = Handle(Geom_BSplineCurve)::DownCast(c)) return Handle(Geom_BSplineCurve)::DownCast(b->Copy());
    if (auto z = Handle(Geom_BezierCurve)::DownCast(c)) {
      // A Bezier runs over [0, 1]; the same poles as a single-span B-spline keep those parameters.
      TColgp_Array1OfPnt poles(1, z->NbPoles());
      TColStd_Array1OfReal weights(1, z->NbPoles());
      for (int i = 1; i <= z->NbPoles(); ++i) { poles(i) = z->Pole(i); weights(i) = z->Weight(i); }
      TColStd_Array1OfReal knots(1, 2);
      TColStd_Array1OfInteger mults(1, 2);
      knots(1) = 0.0; knots(2) = 1.0;
      mults(1) = mults(2) = z->Degree() + 1;
      return new Geom_BSplineCurve(poles, weights, knots, mults, z->Degree());
    }
    if (!(l > f)) return Handle(Geom_BSplineCurve)();
    Handle(GeomAdaptor_Curve) range = new GeomAdaptor_Curve(c, f, l);
    GeomConvert_ApproxCurve ap(range, kTol, GeomAbs_C2, 200, 9);
    if (!ap.HasResult()) return Handle(Geom_BSplineCurve)();
    err = ap.MaxError();
    if (!(err < 1e-3)) return Handle(Geom_BSplineCurve)();
    return ap.Curve();
  }

  gp_Pnt map(const gp_Pnt& p) const {
    gp_XYZ x = p.XYZ();
    g_.Transforms(x);
    return gp_Pnt(x);
  }
  gp_GTrsf g_;
  double grow_;
  bool failed_ = false;
};

}  // namespace

int sk_scale(const SkShape* s, double cx, double cy, double cz, double sx, double sy, double sz, SkShape** out) {
  return guard([&] {
    if (!(sx > 0.0) || !(sy > 0.0) || !(sz > 0.0)) return fail("scale factors must be positive");
    gp_Pnt c(cx, cy, cz);
    if (std::abs(sx - sy) < 1e-12 && std::abs(sx - sz) < 1e-12) {
      gp_Trsf t;
      t.SetScale(c, sx);
      BRepBuilderAPI_Transform tr(s->shape, t, Standard_True);
      if (!tr.IsDone()) return fail("scale failed");
      return put(out, tr.Shape());
    }
    // Non-uniform: x' = c + S (x - c), so the translation part is c - S c.
    gp_GTrsf g;
    g.SetValue(1, 1, sx);
    g.SetValue(2, 2, sy);
    g.SetValue(3, 3, sz);
    g.SetTranslationPart(gp_XYZ(cx * (1 - sx), cy * (1 - sy), cz * (1 - sz)));
    Handle(StretchNurbs) stretch = new StretchNurbs(g, std::max({sx, sy, sz, 1.0}));
    BRepTools_Modifier mod(s->shape, stretch);
    if (!mod.IsDone() || stretch->failed()) return fail("this shape can't be stretched");
    TopoDS_Shape r = mod.ModifiedShape(s->shape);
    if (r.IsNull()) return fail("scale failed");
    // The copy carries the old faces' display triangles, which no longer fit; drop them so it's meshed anew.
    BRepTools::Clean(r);
    return put(out, r);
  });
}

namespace {

// Moves some vertices of a solid (`moves`: old point → new point) and lets the faces follow: a face that stays flat
// stays a plane, a four-sided one that can't becomes a ruled (bilinear) patch, the rest are kept. Only straight edges
// may have a moved end. An empty shape and `err` set when it can't.
TopoDS_Shape move_vertices(const TopoDS_Shape& shape, const std::vector<std::pair<gp_Pnt, gp_Pnt>>& moves, const char*& err) {
  err = "only straight edges can stretch that way";
  double size = 0.0;
  {
    Bnd_Box bb;
    BRepBndLib::Add(shape, bb);
    if (!bb.IsVoid()) size = std::sqrt(bb.SquareExtent());
  }
  const double tol = 1e-6 * (1.0 + size);
  auto moved = [&](const gp_Pnt& p, gp_Pnt& to) {
    for (const auto& m : moves)
      if (m.first.Distance(p) < tol) { to = m.second; return true; }
    to = p;
    return false;
  };
  BRepBuilderAPI_Sewing sew(1e-4 * (1.0 + size * 1e-2));
  int changed = 0;
  for (TopExp_Explorer fx(shape, TopAbs_FACE); fx.More(); fx.Next()) {
    const TopoDS_Face f = TopoDS::Face(fx.Current());
    bool touched = false;
    for (TopExp_Explorer vx(f, TopAbs_VERTEX); vx.More() && !touched; vx.Next()) {
      gp_Pnt to;
      touched = moved(BRep_Tool::Pnt(TopoDS::Vertex(vx.Current())), to);
    }
    if (!touched) { sew.Add(f); continue; }
    ++changed;
    // Each wire again, its straight edges between the new ends.
    const TopoDS_Wire outer = BRepTools::OuterWire(f);
    std::vector<TopoDS_Wire> holes;
    std::vector<gp_Pnt> corners;  // the outer wire's ends in order, when every edge is straight
    bool all_lines = true;
    TopoDS_Wire new_outer;
    for (TopExp_Explorer wx(f, TopAbs_WIRE); wx.More(); wx.Next()) {
      const TopoDS_Wire w = TopoDS::Wire(wx.Current());
      const bool is_outer = w.IsSame(outer);
      BRepBuilderAPI_MakeWire mw;
      int edges = 0;
      for (BRepTools_WireExplorer ex(w, f); ex.More(); ex.Next(), ++edges) {
        const TopoDS_Edge e = ex.Current();
        TopoDS_Vertex v1, v2;
        TopExp::Vertices(e, v1, v2, Standard_True);
        gp_Pnt a, b;
        const bool ma = moved(BRep_Tool::Pnt(v1), a), mb = moved(BRep_Tool::Pnt(v2), b);
        BRepAdaptor_Curve c(e);
        const bool line = c.GetType() == GeomAbs_Line;
        all_lines = all_lines && line;
        if (is_outer) corners.push_back(a);
        if (!ma && !mb) { mw.Add(e); continue; }
        if (!line || a.Distance(b) < tol) return TopoDS_Shape();
        mw.Add(BRepBuilderAPI_MakeEdge(a, b).Edge());
      }
      if (!mw.IsDone() || edges == 0) { err = "the edges couldn't be joined up again"; return TopoDS_Shape(); }
      if (is_outer) new_outer = mw.Wire(); else holes.push_back(mw.Wire());
    }
    if (new_outer.IsNull()) return TopoDS_Shape();
    BRepBuilderAPI_MakeFace mf(new_outer, Standard_True);
    if (mf.IsDone()) {
      for (const auto& h : holes) mf.Add(h);
      TopoDS_Face nf = mf.Face();
      ShapeFix_Face fix(nf);
      fix.Perform();
      sew.Add(fix.Face());
      continue;
    }
    // Not flat any more: a four-sided face of straight edges becomes the ruled patch through its corners.
    if (!holes.empty() || !all_lines || corners.size() != 4) { err = "that would bend a face that can't bend"; return TopoDS_Shape(); }
    TColgp_Array2OfPnt poles(1, 2, 1, 2);
    poles(1, 1) = corners[0];
    poles(2, 1) = corners[1];
    poles(2, 2) = corners[2];
    poles(1, 2) = corners[3];
    TColStd_Array1OfReal knots(1, 2);
    TColStd_Array1OfInteger mults(1, 2);
    knots(1) = 0.0; knots(2) = 1.0;
    mults(1) = mults(2) = 2;
    Handle(Geom_BSplineSurface) patch = new Geom_BSplineSurface(poles, knots, knots, mults, mults, 1, 1);
    BRepBuilderAPI_MakeFace pf(patch, 0.0, 1.0, 0.0, 1.0, 1e-7);
    if (!pf.IsDone()) { err = "that would bend a face that can't bend"; return TopoDS_Shape(); }
    sew.Add(pf.Face());
  }
  if (changed == 0) { err = "nothing to move"; return TopoDS_Shape(); }
  sew.Perform();
  TopoDS_Shape sewn = sew.SewedShape();
  for (TopExp_Explorer x(sewn, TopAbs_SHELL); x.More(); x.Next()) {
    TopoDS_Shell shell = TopoDS::Shell(x.Current());
    if (!BRep_Tool::IsClosed(shell)) continue;
    BRepBuilderAPI_MakeSolid mk(shell);
    if (!mk.IsDone()) continue;
    ShapeFix_Solid fix;
    fix.Init(mk.Solid());
    fix.Perform();
    TopoDS_Shape solid = fix.Solid();
    if (solid.IsNull() || !BRepCheck_Analyzer(solid).IsValid()) continue;
    GProp_GProps props;
    BRepGProp::VolumeProperties(solid, props);
    if (!(props.Mass() > 1e-9)) continue;
    return solid;
  }
  err = "the faces couldn't be joined back into a solid";
  return TopoDS_Shape();
}

}  // namespace

// Moves, turns or scales one closed edge (a rim): the flat face it bounds goes with it and the face on its other side
// runs straight from its far edge(s) to the new rim, so a cylinder's rim scaled up makes a taper (a
// one-axis pull makes an oval top) and moved up makes it taller. The other faces stay.
// `m` is the map, row by row: x' = m[0] x + m[1] y + m[2] z + m[3], and so on for y' and z'. A move or turn keeps
// curves exact; a stretch makes them B-splines.
int sk_map_edge(const SkShape* s, uint32_t edge, const double* m, SkShape** out) {
  return guard([&] {
    gp_Mat lin(m[0], m[1], m[2], m[4], m[5], m[6], m[8], m[9], m[10]);
    const gp_XYZ off(m[3], m[7], m[11]);
    if (!(lin.Determinant() > 1e-12)) return fail("that would fold the edge flat or inside out");
    // Rigid or uniformly scaled: an exact transform.
    const gp_Mat mtm = lin.Transposed().Multiplied(lin);
    const double k2 = mtm(1, 1);
    bool similar = k2 > 0.0;
    for (int i = 1; i <= 3; ++i)
      for (int j = 1; j <= 3; ++j) similar = similar && std::abs(mtm(i, j) - (i == j ? k2 : 0.0)) < 1e-9 * k2;
    const double grow = std::sqrt(std::max({mtm(1, 1), mtm(2, 2), mtm(3, 3), 1.0}));
    TopoDS_Shape sub;
    if (!sub_shape(s->shape, 2, edge, sub) || sub.ShapeType() != TopAbs_EDGE) return fail("no such edge");
    const TopoDS_Edge e = TopoDS::Edge(sub);
    const char* cant = "only a closed edge round a flat face scales on its own";
    // A straight edge: its two ends move and the faces round them follow.
    if (!BRep_Tool::IsClosed(e) && !BRep_Tool::Degenerated(e) && BRepAdaptor_Curve(e).GetType() == GeomAbs_Line) {
      TopoDS_Vertex v1, v2;
      TopExp::Vertices(e, v1, v2);
      std::vector<std::pair<gp_Pnt, gp_Pnt>> moves;
      for (const TopoDS_Vertex& v : {v1, v2}) {
        gp_XYZ p = BRep_Tool::Pnt(v).XYZ();
        gp_XYZ q = p;
        q.Multiply(lin);
        moves.emplace_back(gp_Pnt(p), gp_Pnt(q + off));
      }
      const char* err = nullptr;
      TopoDS_Shape r = move_vertices(s->shape, moves, err);
      if (r.IsNull()) return fail(err ? err : cant);
      return put(out, r);
    }
    if (!BRep_Tool::IsClosed(e) || BRep_Tool::Degenerated(e)) return fail(cant);
    TopTools_IndexedDataMapOfShapeListOfShape ef;
    TopExp::MapShapesAndAncestors(s->shape, TopAbs_EDGE, TopAbs_FACE, ef);
    if (!ef.Contains(e)) return fail(cant);
    TopTools_IndexedMapOfShape around;
    for (const TopoDS_Shape& f : ef.FindFromKey(e)) around.Add(f);
    if (around.Extent() != 2) return fail(cant);
    // The cap: the flat one with a loop of this edge alone, its outer loop (a boss's top) or a hole in it (a tube's
    // inner rim: the hole scales in the face and the face's outer edge stays).
    int cap_i = 0;
    TopoDS_Wire hole_w;
    for (int i = 1; i <= 2 && cap_i == 0; ++i) {
      const TopoDS_Face f = TopoDS::Face(around(i));
      BRepAdaptor_Surface a(f, Standard_False);
      if (a.GetType() != GeomAbs_Plane) continue;
      const TopoDS_Wire outer = BRepTools::OuterWire(f);
      for (TopExp_Explorer wx(f, TopAbs_WIRE); wx.More(); wx.Next()) {
        const TopoDS_Wire w = TopoDS::Wire(wx.Current());
        int n = 0;
        bool has = false;
        for (TopExp_Explorer x(w, TopAbs_EDGE); x.More(); x.Next(), ++n) has = has || x.Current().IsSame(e);
        if (!has || n != 1) continue;
        cap_i = i;
        if (!w.IsSame(outer)) hole_w = w;
        break;
      }
    }
    if (cap_i == 0) return fail(cant);
    const bool hole = !hole_w.IsNull();
    const TopoDS_Face cap = TopoDS::Face(around(cap_i));
    const TopoDS_Face side = TopoDS::Face(around(3 - cap_i));
    // A side's far loop: its edges other than the rim and its seams (edges it holds twice). None for a cone up to a
    // point: nothing to run the side from.
    // (Not "near": MSVC's headers define it away.)
    auto far_loop = [](const TopoDS_Face& sd, const TopoDS_Edge& rim) -> TopoDS_Wire {
      TopTools_MapOfShape taken;
      TopTools_ListOfShape edges;
      for (TopExp_Explorer x(sd, TopAbs_EDGE); x.More(); x.Next()) {
        const TopoDS_Edge d = TopoDS::Edge(x.Current());
        if (d.IsSame(rim) || BRep_Tool::IsClosed(d, sd) || BRep_Tool::Degenerated(d) || !taken.Add(d)) continue;
        edges.Append(d);
      }
      if (edges.IsEmpty()) return TopoDS_Wire();
      BRepBuilderAPI_MakeWire w;
      w.Add(edges);
      if (!w.IsDone() || !BRep_Tool::IsClosed(w.Wire())) return TopoDS_Wire();
      return w.Wire();
    };
    const TopoDS_Wire far_w = far_loop(side, e);
    if (far_w.IsNull()) return fail(cant);
    // Walls that follow: (the wall, its far loop, the loop it now runs to).
    std::vector<std::tuple<TopoDS_Face, TopoDS_Wire, TopoDS_Wire>> walls;
    // The moved rim (and any holes in the cap, which go with it).
    auto scaled = [&](const TopoDS_Shape& x) -> TopoDS_Shape {
      if (similar) {
        gp_Trsf tr;
        tr.SetValues(m[0], m[1], m[2], m[3], m[4], m[5], m[6], m[7], m[8], m[9], m[10], m[11]);
        return BRepBuilderAPI_Transform(x, tr, Standard_True).Shape();
      }
      gp_GTrsf g(lin, off);
      Handle(StretchNurbs) st = new StretchNurbs(g, grow);
      BRepTools_Modifier mod(x, st);
      if (!mod.IsDone() || st->failed()) return TopoDS_Shape();
      return mod.ModifiedShape(x);
    };
    TopoDS_Shape rim2 = scaled(hole ? TopoDS_Shape(hole_w) : TopoDS_Shape(BRepBuilderAPI_MakeWire(e).Wire()));
    if (rim2.IsNull() || rim2.ShapeType() != TopAbs_WIRE) return fail(cant);
    const TopoDS_Wire rim_w = TopoDS::Wire(rim2);
    TopoDS_Face cap2;
    if (hole) {
      // The hole stays in its face: the rest of the face (its outer edge, any other holes) doesn't move.
      const gp_Pln pln = BRepAdaptor_Surface(cap, Standard_False).Plane();
      Bnd_Box box;
      BRepBndLib::Add(cap, box);
      const double tol = 1e-7 * (1.0 + std::sqrt(box.SquareExtent())) + 1e-7;
      for (TopExp_Explorer x(rim_w, TopAbs_EDGE); x.More(); x.Next()) {
        BRepAdaptor_Curve c(TopoDS::Edge(x.Current()));
        for (int k = 0; k <= 8; ++k)
          if (pln.Distance(c.Value(c.FirstParameter() + (c.LastParameter() - c.FirstParameter()) * k / 8.0)) > tol)
            return fail("a hole's rim scales only across its own face");
      }
      BRepBuilderAPI_MakeFace mf(BRep_Tool::Surface(cap), BRepTools::OuterWire(cap));
      if (!mf.IsDone()) return fail(cant);
      for (TopExp_Explorer x(cap, TopAbs_WIRE); x.More(); x.Next()) {
        const TopoDS_Wire w = TopoDS::Wire(x.Current());
        if (w.IsSame(BRepTools::OuterWire(cap))) continue;
        mf.Add(w.IsSame(hole_w) ? rim_w : w);
      }
      cap2 = mf.Face();
      ShapeFix_Face ff(cap2);
      ff.Perform();
      cap2 = ff.Face();
    } else {
      BRepBuilderAPI_MakeFace mf(rim_w, Standard_True);
      if (!mf.IsDone()) return fail("the rim isn't flat any more");
      for (TopExp_Explorer x(cap, TopAbs_WIRE); x.More(); x.Next()) {
        const TopoDS_Wire w = TopoDS::Wire(x.Current());
        if (w.IsSame(BRepTools::OuterWire(cap))) continue;
        TopoDS_Shape h = scaled(w);
        if (h.IsNull() || h.ShapeType() != TopAbs_WIRE) return fail(cant);
        mf.Add(TopoDS::Wire(h));
        // A hole of one closed edge (a tube's top ring): the wall down from it follows too, ruled from its far loop.
        TopTools_IndexedMapOfShape hole_edges;
        TopExp::MapShapes(w, TopAbs_EDGE, hole_edges);
        if (hole_edges.Extent() != 1) continue;
        const TopoDS_Edge he = TopoDS::Edge(hole_edges(1));
        if (!ef.Contains(he)) continue;
        for (const TopoDS_Shape& g : ef.FindFromKey(he)) {
          if (g.IsSame(cap)) continue;
          const TopoDS_Face wall = TopoDS::Face(g);
          const TopoDS_Wire wall_far = far_loop(wall, he);
          if (wall_far.IsNull()) return fail("a hole's wall has nothing to run from");
          walls.emplace_back(wall, wall_far, TopoDS::Wire(h));
          break;
        }
      }
      cap2 = mf.Face();
    }
    // Face it the way the old cap faced.
    {
      BRepGProp_Face a(cap), b(cap2);
      Standard_Real u1, u2, v1, v2;
      a.Bounds(u1, u2, v1, v2);
      gp_Pnt p; gp_Vec na, nb;
      a.Normal((u1 + u2) / 2, (v1 + v2) / 2, p, na);
      b.Bounds(u1, u2, v1, v2);
      b.Normal((u1 + u2) / 2, (v1 + v2) / 2, p, nb);
      if (na.Dot(nb) < 0) cap2.Reverse();
    }
    // The side (and any hole's wall), ruled from the far loop to the scaled rim.
    walls.emplace(walls.begin(), side, far_w, rim_w);
    TopTools_MapOfShape replaced;
    replaced.Add(cap);
    std::vector<TopoDS_Shape> ruled;
    for (const auto& [wall, from, to] : walls) {
      BRepOffsetAPI_ThruSections ts(Standard_False, Standard_True, 1e-6);
      ts.AddWire(from);
      ts.AddWire(to);
      ts.CheckCompatibility(Standard_True);
      ts.Build();
      if (!ts.IsDone()) return fail("the side couldn't follow the rim");
      replaced.Add(wall);
      ruled.push_back(ts.Shape());
    }
    BRepBuilderAPI_Sewing sew(1e-4);
    for (TopExp_Explorer x(s->shape, TopAbs_FACE); x.More(); x.Next())
      if (!replaced.Contains(x.Current())) sew.Add(x.Current());
    sew.Add(cap2);
    for (const TopoDS_Shape& r : ruled)
      for (TopExp_Explorer x(r, TopAbs_FACE); x.More(); x.Next()) sew.Add(x.Current());
    sew.Perform();
    TopoDS_Shape sewn = sew.SewedShape();
    for (TopExp_Explorer x(sewn, TopAbs_SHELL); x.More(); x.Next()) {
      TopoDS_Shell shell = TopoDS::Shell(x.Current());
      if (!BRep_Tool::IsClosed(shell)) continue;
      BRepBuilderAPI_MakeSolid mk(shell);
      if (!mk.IsDone()) continue;
      ShapeFix_Solid fix;
      fix.Init(mk.Solid());
      fix.Perform();
      TopoDS_Shape solid = fix.Solid();
      if (solid.IsNull() || !BRepCheck_Analyzer(solid).IsValid()) continue;
      GProp_GProps props;
      BRepGProp::VolumeProperties(solid, props);
      if (!(props.Mass() > 1e-9)) continue;
      return put(out, solid);
    }
    return fail("the rim couldn't be joined back to the body");
  });
}

// Moves, turns or scales a flat face whose edges are all straight: its corners go by `m` (as sk_map_edge) and the
// faces beside it follow (flat where they stay flat, ruled where four corners no longer lie in a plane), so a box's
// top scaled down makes a frustum. A round face (one closed edge) goes through sk_map_edge on its rim instead.
int sk_map_face(const SkShape* s, uint32_t face, const double* m, SkShape** out) {
  return guard([&] {
    gp_Mat lin(m[0], m[1], m[2], m[4], m[5], m[6], m[8], m[9], m[10]);
    const gp_XYZ off(m[3], m[7], m[11]);
    if (!(lin.Determinant() > 1e-12)) return fail("that would fold the face flat or inside out");
    TopoDS_Shape sub;
    if (!sub_shape(s->shape, 1, face, sub) || sub.ShapeType() != TopAbs_FACE) return fail("no such face");
    const TopoDS_Face f = TopoDS::Face(sub);
    if (BRepAdaptor_Surface(f, Standard_False).GetType() != GeomAbs_Plane) return fail("only a flat face scales on its own");
    std::vector<std::pair<gp_Pnt, gp_Pnt>> moves;
    TopTools_IndexedMapOfShape verts;
    TopExp::MapShapes(f, TopAbs_VERTEX, verts);
    for (int i = 1; i <= verts.Extent(); ++i) {
      gp_XYZ p = BRep_Tool::Pnt(TopoDS::Vertex(verts(i))).XYZ();
      gp_XYZ q = p;
      q.Multiply(lin);
      moves.emplace_back(gp_Pnt(p), gp_Pnt(q + off));
    }
    if (moves.empty()) return fail("only a flat face scales on its own");
    const char* err = nullptr;
    TopoDS_Shape r = move_vertices(s->shape, moves, err);
    if (r.IsNull()) return fail(err ? err : "the faces beside it can't follow");
    return put(out, r);
  });
}

// Moves the given faces along their normals by `distance` (curved faces too); the neighbours stretch to follow.
namespace {

// Offsets the given faces of `shape` (others stay); an empty shape when OCCT can't.
TopoDS_Shape offset_some(const TopoDS_Shape& shape, const std::vector<TopoDS_Face>& faces, double distance) {
  BRepOffset_MakeOffset mo;
  mo.Initialize(shape, 0.0, 1.0e-6, BRepOffset_Skin, Standard_False, Standard_False, GeomAbs_Intersection, Standard_False);
  for (const auto& f : faces) mo.SetOffsetOnFace(f, distance);
  // Stoppable: Cancel, or this thread's time limit (an offset can run for hours on some parts, #52/#59).
  Handle(SkProgress) progress = new SkProgress();
  mo.MakeOffsetShape(progress->Start());
  if (stop_now() || !mo.IsDone()) return TopoDS_Shape();
  TopoDS_Shape r = mo.Shape();
  if (r.IsNull()) return r;
  // The result can come back as a shell; close it into a solid.
  if (r.ShapeType() != TopAbs_SOLID && r.ShapeType() != TopAbs_COMPSOLID && r.ShapeType() != TopAbs_COMPOUND) {
    if (r.ShapeType() != TopAbs_SHELL) return TopoDS_Shape();
    BRepBuilderAPI_MakeSolid ms(TopoDS::Shell(r));
    if (!ms.IsDone()) return TopoDS_Shape();
    r = ms.Solid();
  }
  BRepCheck_Analyzer check(r);
  if (!check.IsValid() || !(volume_of(r) > 1e-9)) return TopoDS_Shape();
  return r;
}

// Offsets every face of a solid uniformly via MakeOffsetShape (handles chamfered bodies where SetOffsetOnFace fails).
TopoDS_Shape offset_whole_solid(const TopoDS_Shape& shape, double distance) {
  BRepOffsetAPI_MakeOffsetShape off;
  off.PerformByJoin(shape, distance, 1.0e-5, BRepOffset_Skin, Standard_False, Standard_False, GeomAbs_Intersection);
  if (stop_now() || !off.IsDone()) return TopoDS_Shape();
  TopoDS_Shape r = off.Shape();
  if (r.IsNull()) return TopoDS_Shape();
  if (r.ShapeType() != TopAbs_SOLID) {
    TopExp_Explorer skin(r, TopAbs_SHELL);
    if (!skin.More()) return TopoDS_Shape();
    BRepBuilderAPI_MakeSolid ms(TopoDS::Shell(skin.Current()));
    if (!ms.IsDone()) return TopoDS_Shape();
    TopoDS_Solid solid = ms.Solid();
    BRepLib::OrientClosedSolid(solid);
    r = solid;
  }
  BRepCheck_Analyzer check(r);
  if (!check.IsValid() || !(volume_of(r) > 1e-9)) return TopoDS_Shape();
  return r;
}

// Outward normal of a face at a point on (or near) it.
bool normal_at(const TopoDS_Face& f, const gp_Pnt& p, gp_Dir& n) {
  Handle(Geom_Surface) g = BRep_Tool::Surface(f);
  if (g.IsNull()) return false;
  ShapeAnalysis_Surface sas(g);
  gp_Pnt2d uv = sas.ValueOfUV(p, 1e-6);
  BRepGProp_Face gf(f);
  gp_Pnt q;
  gp_Vec v;
  gf.Normal(uv.X(), uv.Y(), q, v);  // flipped for the face's orientation
  if (v.Magnitude() <= 1e-12) return false;
  n = gp_Dir(v);
  return true;
}

// Whether two faces meet smoothly (tangent) along an edge, judged at its middle.
bool tangent_along(const TopoDS_Edge& e, const TopoDS_Face& a, const TopoDS_Face& b) {
  BRepAdaptor_Curve c(e);
  gp_Pnt m = c.Value((c.FirstParameter() + c.LastParameter()) / 2.0);
  gp_Dir na, nb;
  return normal_at(a, m, na) && normal_at(b, m, nb) && na.Angle(nb) < 1e-3;
}

// Whether two faces lie on the same plane, cylinder, cone or sphere.
bool same_surface(const TopoDS_Face& a, const TopoDS_Face& b) {
  BRepAdaptor_Surface sa(a), sb(b);
  if (sa.GetType() != sb.GetType()) return false;
  const double tol = 1e-6;
  switch (sa.GetType()) {
    case GeomAbs_Plane:
      return sa.Plane().Axis().Direction().IsParallel(sb.Plane().Axis().Direction(), 1e-9) && sa.Plane().Distance(sb.Plane().Location()) < tol;
    case GeomAbs_Cylinder:
      return std::abs(sa.Cylinder().Radius() - sb.Cylinder().Radius()) < tol && sa.Cylinder().Axis().IsCoaxial(sb.Cylinder().Axis(), 1e-9, tol);
    case GeomAbs_Cone:
      return std::abs(sa.Cone().SemiAngle() - sb.Cone().SemiAngle()) < 1e-9 && sa.Cone().Apex().Distance(sb.Cone().Apex()) < tol &&
             sa.Cone().Axis().Direction().IsParallel(sb.Cone().Axis().Direction(), 1e-9);
    case GeomAbs_Sphere:
      return std::abs(sa.Sphere().Radius() - sb.Sphere().Radius()) < tol && sa.Sphere().Location().Distance(sb.Sphere().Location()) < tol;
    default:
      return false;
  }
}

// A round blend's radius: a cylinder's, or a torus' tube.
double blend_radius(const TopoDS_Face& f) {
  BRepAdaptor_Surface sf(f);
  if (sf.GetType() == GeomAbs_Torus) return sf.Torus().MinorRadius();
  if (sf.GetType() == GeomAbs_Cylinder) return sf.Cylinder().Radius();
  return -1.0;
}

// Moving flat faces that have fillets running along them, the way a direct modeler does: the fillets come off, the
// faces move, and the same fillets go back on between the moved faces and their old neighbours.
TopoDS_Shape offset_keeping_fillets(const TopoDS_Shape& shape, const std::vector<TopoDS_Face>& faces, double distance) {
  TopTools_IndexedDataMapOfShapeListOfShape edge_faces;
  TopExp::MapShapesAndAncestors(shape, TopAbs_EDGE, TopAbs_FACE, edge_faces);
  auto other = [&](const TopoDS_Edge& e, const TopoDS_Face& f) -> TopoDS_Face {
    if (!edge_faces.Contains(e)) return TopoDS_Face();
    for (TopTools_ListIteratorOfListOfShape it(edge_faces.FindFromKey(e)); it.More(); it.Next())
      if (!it.Value().IsSame(f)) return TopoDS::Face(it.Value());
    return TopoDS_Face();
  };
  struct Blend { TopoDS_Face face; TopoDS_Face moved; TopoDS_Face partner; double radius; };
  std::vector<Blend> blends;
  TopTools_ListOfShape remove;
  for (const auto& f : faces) {
    if (BRepAdaptor_Surface(f).GetType() != GeomAbs_Plane) return TopoDS_Shape();
    for (TopExp_Explorer ex(f, TopAbs_EDGE); ex.More(); ex.Next()) {
      TopoDS_Edge e = TopoDS::Edge(ex.Current());
      TopoDS_Face b = other(e, f);
      double r = b.IsNull() ? -1.0 : blend_radius(b);
      if (r <= 0.0 || !tangent_along(e, f, b) || remove.Contains(b)) continue;
      // The blend's partner: the face it meets smoothly on its far side.
      TopoDS_Face partner;
      for (TopExp_Explorer eb(b, TopAbs_EDGE); eb.More() && partner.IsNull(); eb.Next()) {
        TopoDS_Edge e2 = TopoDS::Edge(eb.Current());
        TopoDS_Face g = other(e2, b);
        if (!g.IsNull() && !g.IsSame(f) && tangent_along(e2, b, g)) partner = g;
      }
      if (partner.IsNull()) return TopoDS_Shape();
      remove.Append(b);
      blends.push_back({b, f, partner, r});
    }
  }
  if (blends.empty()) return TopoDS_Shape();
  BRepAlgoAPI_Defeaturing df;
  df.SetShape(shape);
  df.AddFacesToRemove(remove);
  df.SetRunParallel(Standard_False);
  df.SetToFillHistory(Standard_True);
  Handle(SkProgress) progress = new SkProgress();
  df.Build(progress->Start());
  if (stop_now() || !df.IsDone() || df.HasErrors()) return TopoDS_Shape();
  TopoDS_Shape bare = df.Shape();
  // The moved faces in the defeatured shape (they grew to fill where the fillets were).
  std::vector<TopoDS_Face> targets;
  TopTools_IndexedMapOfShape bare_faces;
  TopExp::MapShapes(bare, TopAbs_FACE, bare_faces);
  for (const auto& f : faces) {
    for (int i = 1; i <= bare_faces.Extent(); ++i) {
      TopoDS_Face g = TopoDS::Face(bare_faces(i));
      if (same_surface(f, g)) targets.push_back(g);
    }
  }
  if (targets.empty()) return TopoDS_Shape();
  TopoDS_Shape moved = offset_some(bare, targets, distance);
  if (moved.IsNull()) return moved;
  // Join faces and edges the round trip cut into pieces, so each fillet goes back on as one face.
  {
    ShapeUpgrade_UnifySameDomain unify(moved, Standard_True, Standard_True, Standard_False);
    unify.Build();
    moved = unify.Shape();
  }
  // Fillet again where a moved face meets its blend's partner.
  TopTools_IndexedDataMapOfShapeListOfShape moved_edges;
  TopExp::MapShapesAndAncestors(moved, TopAbs_EDGE, TopAbs_FACE, moved_edges);
  BRepFilletAPI_MakeFillet mk(moved);
  int added = 0;
  for (const auto& bl : blends) {
    gp_Pln was = BRepAdaptor_Surface(bl.moved).Plane();
    gp_Dir n;
    BRepGProp_Face gf(bl.moved);
    double u0, u1, v0, v1;
    gf.Bounds(u0, u1, v0, v1);
    gp_Pnt p;
    gp_Vec nv;
    gf.Normal((u0 + u1) / 2, (v0 + v1) / 2, p, nv);
    if (nv.Magnitude() <= 0.0) return TopoDS_Shape();
    gp_Pln now = was.Translated(gp_Vec(gp_Dir(nv)) * distance);
    for (int i = 1; i <= moved_edges.Extent(); ++i) {
      const TopTools_ListOfShape& fl = moved_edges(i);
      if (fl.Extent() != 2) continue;
      TopoDS_Face a = TopoDS::Face(fl.First()), b = TopoDS::Face(fl.Last());
      auto on_now = [&](const TopoDS_Face& g) {
        BRepAdaptor_Surface sg(g);
        return sg.GetType() == GeomAbs_Plane && sg.Plane().Axis().Direction().IsParallel(now.Axis().Direction(), 1e-9) &&
               now.Distance(sg.Plane().Location()) < 1e-6;
      };
      if ((on_now(a) && same_surface(b, bl.partner)) || (on_now(b) && same_surface(a, bl.partner))) {
        mk.Add(bl.radius, TopoDS::Edge(moved_edges.FindKey(i)));
        ++added;
      }
    }
  }
  if (added == 0 || stop_now()) return TopoDS_Shape();
  mk.Build(progress->Start());
  if (stop_now() || !mk.IsDone()) return TopoDS_Shape();
  // Join faces and edges the round trip cut into pieces.
  ShapeUpgrade_UnifySameDomain unify(mk.Shape(), Standard_True, Standard_True, Standard_False);
  unify.Build();
  TopoDS_Shape r = unify.Shape();
  BRepCheck_Analyzer check(r);
  if (!check.IsValid() || !(volume_of(r) > 1e-9)) return TopoDS_Shape();
  return r;
}

// Pulling flat faces out past where they'd shrink to nothing (a chamfer pulled into its corner) leaves them gone,
// the neighbours meeting again (observed 367–368): the faces come off, if what's left lies behind every moved plane.
TopoDS_Shape offset_past_collapse(const TopoDS_Shape& shape, const std::vector<TopoDS_Face>& faces, double distance) {
  if (distance <= 0.0) return TopoDS_Shape();
  std::vector<gp_Pln> moved;
  TopTools_ListOfShape remove;
  for (const auto& f : faces) {
    BRepAdaptor_Surface sf(f);
    if (sf.GetType() != GeomAbs_Plane) return TopoDS_Shape();
    BRepGProp_Face gf(f);
    double u0, u1, v0, v1;
    gf.Bounds(u0, u1, v0, v1);
    gp_Pnt p;
    gp_Vec n;
    gf.Normal((u0 + u1) / 2, (v0 + v1) / 2, p, n);
    if (n.Magnitude() <= 0.0) return TopoDS_Shape();
    moved.emplace_back(p.Translated(gp_Vec(gp_Dir(n)) * distance), gp_Dir(n));
    remove.Append(f);
  }
  BRepAlgoAPI_Defeaturing df;
  df.SetShape(shape);
  df.AddFacesToRemove(remove);
  df.SetRunParallel(Standard_False);
  Handle(SkProgress) progress = new SkProgress();
  df.Build(progress->Start());
  if (stop_now() || !df.IsDone() || df.HasErrors()) return TopoDS_Shape();
  TopoDS_Shape r = df.Shape();
  for (TopExp_Explorer ex(r, TopAbs_VERTEX); ex.More(); ex.Next()) {
    gp_Pnt q = BRep_Tool::Pnt(TopoDS::Vertex(ex.Current()));
    for (const auto& pl : moved) {
      if (gp_Vec(pl.Location(), q).Dot(gp_Vec(pl.Axis().Direction())) > 1e-6) return TopoDS_Shape();
    }
  }
  BRepCheck_Analyzer check(r);
  if (!check.IsValid() || !(volume_of(r) > 1e-9)) return TopoDS_Shape();
  return r;
}

}  // namespace

// A flat face's outward normal and its plane's offset along it (n·p for any point p on the plane).
bool face_level(const TopoDS_Face& f, gp_Dir& n, double& h) {
  BRepAdaptor_Surface sf(f);
  if (sf.GetType() != GeomAbs_Plane) return false;
  gp_Pln pl = sf.Plane();
  n = pl.Axis().Direction();
  // A mirrored body's planes are left-handed: their axis points against the surface's normal.
  if (!pl.Direct()) n.Reverse();
  if (f.Orientation() == TopAbs_REVERSED) n.Reverse();
  h = gp_Vec(pl.Location().XYZ()).Dot(gp_Vec(n));
  return true;
}

namespace {

// A point strictly inside `f`'s trimmed domain.
bool interior_point(const TopoDS_Face& f, gp_Pnt& out) {
  double u0, u1, v0, v1;
  BRepTools::UVBounds(f, u0, u1, v0, v1);
  Handle(Geom_Surface) surf = BRep_Tool::Surface(f);
  if (surf.IsNull()) return false;
  BRepTopAdaptor_FClass2d in_face(f, 1e-9);
  const int grid = 16;
  for (int ring = 0; ring <= grid / 2; ++ring)
    for (int i = grid / 2 - ring; i <= grid / 2 + ring; ++i)
      for (int j = grid / 2 - ring; j <= grid / 2 + ring; ++j) {
        if (std::max(std::abs(i - grid / 2), std::abs(j - grid / 2)) != ring) continue;
        const gp_Pnt2d uv(u0 + (u1 - u0) * i / grid, v0 + (v1 - v0) * j / grid);
        if (in_face.Perform(uv) != TopAbs_IN) continue;
        out = surf->Value(uv.X(), uv.Y());
        return true;
      }
  return false;
}

// Pulling flat faces inward when adjacent angled/chamfered faces meet at multi-face corners or get consumed:
// trims each picked face's local material in front of its moved plane while refusing if any unrelated protrusion
// or unpicked parallel step face would be cut away.
TopoDS_Shape offset_inward_trim(const TopoDS_Shape& shape, const std::vector<TopoDS_Face>& faces, double distance) {
  if (distance >= 0.0 || faces.empty()) return TopoDS_Shape();
  struct Plan {
    gp_Dir n;
    double h;
    std::vector<std::pair<gp_Dir, double>> bounds;  // concave step planes keeping cut on `f`'s side
  };
  TopTools_IndexedDataMapOfShapeListOfShape edge_faces;
  TopExp::MapShapesAndAncestors(shape, TopAbs_EDGE, TopAbs_FACE, edge_faces);
  std::vector<Plan> plans;
  plans.reserve(faces.size());
  for (const auto& f : faces) {
    gp_Dir n;
    double h = 0.0;
    if (!face_level(f, n, h)) return TopoDS_Shape();
    gp_Pnt mid;
    if (!interior_point(f, mid)) return TopoDS_Shape();
    Plan plan{n, h, {}};
    // A concave neighbour (its outward normal points toward `f`'s interior) bounds a step, so the cut stays on
    // `f`'s side of the step instead of slicing into a wider base below it.
    for (TopExp_Explorer ex(f, TopAbs_EDGE); ex.More(); ex.Next()) {
      const TopoDS_Edge e = TopoDS::Edge(ex.Current());
      if (BRep_Tool::Degenerated(e) || !edge_faces.Contains(e)) continue;
      for (TopTools_ListIteratorOfListOfShape it(edge_faces.FindFromKey(e)); it.More(); it.Next()) {
        const TopoDS_Face w = TopoDS::Face(it.Value());
        if (w.IsSame(f)) continue;
        gp_Dir wn;
        double wh = 0.0;
        if (!face_level(w, wn, wh)) continue;
        const double side = gp_Vec(wn).Dot(gp_Vec(mid.XYZ())) - wh;
        if (side > 1e-5 && wn.Dot(n) <= 1e-5) plan.bounds.push_back({wn, wh});
      }
    }
    plans.push_back(std::move(plan));
  }
  Bnd_Box box;
  BRepBndLib::Add(shape, box);
  if (box.IsVoid()) return TopoDS_Shape();
  const double diag = std::sqrt(box.SquareExtent());
  if (!(diag > 1e-6)) return TopoDS_Shape();
  const double extent = 2.0 * diag + 10.0 * std::abs(distance);
  const double tol = 1e-4 * (1.0 + diag);
  const double probe_step = std::min(1e-3, std::abs(distance) * 0.25);

  TopoDS_Shape cur = shape;
  for (const Plan& plan : plans) {
    if (stop_now()) return TopoDS_Shape();
    // Locate faces currently lying on this target plane (multi-face cuts may have trimmed earlier ones).
    std::vector<TopoDS_Face> matched;
    std::vector<gp_Pnt> probes;
    for (TopExp_Explorer fx(cur, TopAbs_FACE); fx.More(); fx.Next()) {
      const TopoDS_Face g = TopoDS::Face(fx.Current());
      gp_Dir gn;
      double gh = 0.0;
      if (!face_level(g, gn, gh)) continue;
      if (gn.Dot(plan.n) > 1.0 - 1e-5 && std::abs(gh - plan.h) < 1e-4) {
        gp_Pnt mid;
        if (interior_point(g, mid)) {
          matched.push_back(g);
          probes.push_back(mid);
        }
      }
    }
    if (matched.empty()) return TopoDS_Shape();
    // Only require the faces on `plan` that were originally picked to be cut; guard against unpicked coplanar or
    // intermediate parallel step faces in the slab `(moved_h, h]`.
    const double moved_h = plan.h + distance;
    TopoDS_Shape slab = halfspace_box(plan.n, moved_h, probes[0], extent);
    for (const auto& [bn, bh] : plan.bounds) {
      BRepAlgoAPI_Common clip(slab, halfspace_box(bn, bh, probes[0], extent));
      if (stop_now() || !clip.IsDone() || clip.HasErrors()) return TopoDS_Shape();
      slab = clip.Shape();
    }
    BRepAlgoAPI_Common slice(cur, slab);
    if (stop_now() || !slice.IsDone() || slice.HasErrors()) return TopoDS_Shape();

    // Pick only the connected solid(s) of `slice` touching the originally picked face(s) on this plane.
    std::vector<gp_Pnt> picked_probes;
    for (const auto& orig : faces) {
      gp_Dir on;
      double oh = 0.0;
      if (!face_level(orig, on, oh)) continue;
      if (on.Dot(plan.n) > 1.0 - 1e-5 && std::abs(oh - plan.h) < 1e-4) {
        gp_Pnt mid;
        if (interior_point(orig, mid)) picked_probes.push_back(mid);
      }
    }
    if (picked_probes.empty()) return TopoDS_Shape();

    TopTools_MapOfShape picked_map;
    for (const auto& orig : faces) picked_map.Add(orig);

    TopoDS_Compound to_cut;
    BRep_Builder bb;
    bb.MakeCompound(to_cut);
    int pieces = 0;
    for (TopExp_Explorer sx(slice.Shape(), TopAbs_SOLID); sx.More(); sx.Next()) {
      const TopoDS_Shape piece = sx.Current();
      bool touches_picked = false;
      for (const gp_Pnt& p : picked_probes) {
        const gp_Pnt inside = p.Translated(gp_Vec(plan.n) * (-probe_step));
        BRepClass3d_SolidClassifier cls(piece, inside, 1e-5);
        if (cls.State() == TopAbs_IN || cls.State() == TopAbs_ON) {
          touches_picked = true;
          break;
        }
      }
      if (!touches_picked) continue;
      // Refuse if the cut piece protrudes past the picked face's plane (e.g., an adjacent taller step/tower).
      for (TopExp_Explorer vx(piece, TopAbs_VERTEX); vx.More(); vx.Next()) {
        const gp_Pnt q = BRep_Tool::Pnt(TopoDS::Vertex(vx.Current()));
        if (gp_Vec(plan.n).Dot(gp_Vec(q.XYZ())) > plan.h + tol) return TopoDS_Shape();
      }
      // Refuse if the cut piece swallows an unpicked parallel face in the slab (e.g., another prong or lower step).
      for (TopExp_Explorer fx(shape, TopAbs_FACE); fx.More(); fx.Next()) {
        const TopoDS_Face g = TopoDS::Face(fx.Current());
        if (picked_map.Contains(g)) continue;
        gp_Dir gn;
        double gh = 0.0;
        if (!face_level(g, gn, gh)) continue;
        if (gn.Dot(plan.n) <= 1.0 - 1e-5) continue;
        if (gh <= moved_h - 1e-4 || gh > plan.h + tol) continue;
        gp_Pnt gmid;
        if (!interior_point(g, gmid)) continue;
        const gp_Pnt gin = gmid.Translated(gp_Vec(plan.n) * (-std::min(probe_step, std::max(1e-5, (gh - moved_h) * 0.25))));
        BRepClass3d_SolidClassifier cls(piece, gin, 1e-5);
        if (cls.State() == TopAbs_IN || cls.State() == TopAbs_ON) return TopoDS_Shape();
      }
      bb.Add(to_cut, piece);
      ++pieces;
    }
    if (pieces == 0) return TopoDS_Shape();
    BRepAlgoAPI_Cut cut(cur, to_cut);
    if (stop_now() || !cut.IsDone() || cut.HasErrors()) return TopoDS_Shape();
    cur = merged_result(cut);
    int solids = 0;
    for (TopExp_Explorer sx(cur, TopAbs_SOLID); sx.More(); sx.Next()) ++solids;
    if (solids != 1) return TopoDS_Shape();
  }
  BRepCheck_Analyzer check(cur);
  if (!check.IsValid() || !(volume_of(cur) > 1e-9)) return TopoDS_Shape();
  return cur;
}

}  // namespace


// Delete Face: the faces come out and their neighbours extend to close the body (BRepAlgoAPI_Defeaturing).
// For the test of guard: reads from an address nothing is at.
int sk_fault_test(uint64_t where) {
  return guard([&] { return sk_bad_read(reinterpret_cast<void*>(uintptr_t(where))); });
}

int sk_remove_faces(const SkShape* s, const uint32_t* ids, size_t n, SkShape** out) {
  return guard([&] {
    TopTools_IndexedMapOfShape map;
    TopExp::MapShapes(s->shape, TopAbs_FACE, map);
    BRepAlgoAPI_Defeaturing mk;
    mk.SetShape(s->shape);
    for (size_t i = 0; i < n; ++i) {
      if (ids[i] >= uint32_t(map.Extent())) return fail("no such face");
      mk.AddFaceToRemove(map(int(ids[i]) + 1));
    }
    mk.SetRunParallel(Standard_True);
    mk.Build();
    if (!mk.IsDone() || mk.HasErrors()) return fail("the hole the face leaves can't be filled");
    // When it can't close the gap it hands the body back untouched (with a warning): that's a refusal too.
    TopTools_IndexedMapOfShape after;
    TopExp::MapShapes(mk.Shape(), TopAbs_FACE, after);
    if (mk.HasWarnings() || after.Extent() >= map.Extent()) return fail("the hole the face leaves can't be filled");
    BRepCheck_Analyzer check(mk.Shape());
    if (!check.IsValid()) return fail("the hole the face leaves can't be filled");
    return put(out, mk.Shape());
  });
}

namespace {

// Whether every edge of `wire` lies on `surface` (sampled), so a face can keep that surface.
bool wire_on_surface(const TopoDS_Wire& wire, const Handle(Geom_Surface)& surface, double tol) {
  ShapeAnalysis_Surface on(surface);
  for (TopExp_Explorer ex(wire, TopAbs_EDGE); ex.More(); ex.Next()) {
    BRepAdaptor_Curve c(TopoDS::Edge(ex.Current()));
    for (int k = 0; k <= 6; ++k) {
      const gp_Pnt p = c.Value(c.FirstParameter() + (c.LastParameter() - c.FirstParameter()) * k / 6.0);
      on.ValueOfUV(p, tol);
      if (on.Gap() > tol) return false;
    }
  }
  return true;
}

}  // namespace

// Moves faces by `d` and reshapes the faces around them to meet them, as a face dragged in any direction does: the
// moved faces go as they are; a face that touches them keeps its own surface when its new outline still lies on it,
// else becomes the plane through that outline, else a smooth patch spanned by it. Edges running from a moved corner
// to one that stays must be straight.
int sk_reshape_faces(const SkShape* s, const uint32_t* ids, size_t n, double dx, double dy, double dz, SkShape** out) {
  return guard([&] {
    if (n == 0) return fail("no faces to move");
    const gp_Vec by(dx, dy, dz);
    if (by.Magnitude() < 1e-12) return fail("no move");
    gp_Trsf move;
    move.SetTranslation(by);
    TopTools_IndexedMapOfShape faces;
    TopExp::MapShapes(s->shape, TopAbs_FACE, faces);
    TopTools_MapOfShape picked, corners;
    for (size_t i = 0; i < n; ++i) {
      if (ids[i] >= uint32_t(faces.Extent())) return fail("no such face");
      const TopoDS_Shape& f = faces(int(ids[i]) + 1);
      picked.Add(f);
      for (TopExp_Explorer ex(f, TopAbs_VERTEX); ex.More(); ex.Next()) corners.Add(ex.Current());
    }
    const double tol = 1e-6;
    // Each edge as it ends up: moved along, kept, or a straight edge stretched from a kept corner to a moved one.
    TopTools_DataMapOfShapeShape edges;
    TopTools_IndexedDataMapOfShapeListOfShape edge_faces;
    TopExp::MapShapesAndAncestors(s->shape, TopAbs_EDGE, TopAbs_FACE, edge_faces);
    for (int i = 1; i <= edge_faces.Extent(); ++i) {
      const TopoDS_Edge e = TopoDS::Edge(edge_faces.FindKey(i));
      TopoDS_Vertex a, b;
      TopExp::Vertices(e, a, b);
      const bool ma = !a.IsNull() && corners.Contains(a), mb = !b.IsNull() && corners.Contains(b);
      bool on_picked = false;
      for (TopTools_ListIteratorOfListOfShape it(edge_faces(i)); it.More(); it.Next()) on_picked |= picked.Contains(it.Value());
      TopoDS_Shape now;
      if (!ma && !mb) {
        now = e;
      } else if (on_picked || (ma && mb)) {
        now = BRepBuilderAPI_Transform(e, move, Standard_True).Shape();
      } else {
        BRepAdaptor_Curve c(e);
        if (c.GetType() != GeomAbs_Line) return fail("a curved edge runs from the moved faces to ones that stay");
        gp_Pnt pa = BRep_Tool::Pnt(a), pb = BRep_Tool::Pnt(b);
        if (ma) pa.Translate(by);
        if (mb) pb.Translate(by);
        if (pa.Distance(pb) < tol) return fail("an edge would shrink to nothing");
        BRepBuilderAPI_MakeEdge mk(pa, pb);
        if (!mk.IsDone()) return fail("an edge can't be made");
        // Same direction as the edge it replaces, so wires keep their sense.
        now = mk.Edge();
      }
      edges.Bind(e, now);
    }
    BRepBuilderAPI_Sewing sew(1e-5);
    for (int i = 1; i <= faces.Extent(); ++i) {
      const TopoDS_Face f = TopoDS::Face(faces(i));
      if (picked.Contains(f)) {
        sew.Add(BRepBuilderAPI_Transform(f, move, Standard_True).Shape());
        continue;
      }
      bool touched = false;
      for (TopExp_Explorer ex(f, TopAbs_VERTEX); ex.More() && !touched; ex.Next()) touched = corners.Contains(ex.Current());
      if (!touched) {
        sew.Add(f);
        continue;
      }
      // Its outlines again, from the edges as they now are.
      std::vector<TopoDS_Wire> wires;
      const TopoDS_Wire outer = BRepTools::OuterWire(f);
      bool outer_first = true;
      for (TopoDS_Iterator wi(f); wi.More(); wi.Next()) {
        if (wi.Value().ShapeType() != TopAbs_WIRE) continue;
        const TopoDS_Wire w = TopoDS::Wire(wi.Value());
        BRepBuilderAPI_MakeWire mk;
        for (BRepTools_WireExplorer ex(w, f); ex.More(); ex.Next()) {
          TopoDS_Edge ne = TopoDS::Edge(edges.Find(ex.Current()));
          if (ex.Current().Orientation() == TopAbs_REVERSED) ne.Reverse();
          mk.Add(ne);
          if (!mk.IsDone()) return fail("a face's outline doesn't close after the move");
        }
        if (w.IsSame(outer)) {
          wires.insert(wires.begin(), mk.Wire());
          outer_first = true;
        } else {
          wires.push_back(mk.Wire());
        }
      }
      (void)outer_first;
      if (wires.empty()) return fail("a face has no outline");
      TopoDS_Face made;
      Handle(Geom_Surface) own = BRep_Tool::Surface(f);
      bool fits = true;
      for (const TopoDS_Wire& w : wires) fits = fits && wire_on_surface(w, own, tol * 10.0);
      if (fits) {
        BRepBuilderAPI_MakeFace mk(own, wires[0], Standard_True);
        for (size_t k = 1; k < wires.size() && mk.IsDone(); ++k) mk.Add(wires[k]);
        if (mk.IsDone()) made = mk.Face();
      }
      if (made.IsNull()) {
        TopoDS_Compound all;
        BRep_Builder bb;
        bb.MakeCompound(all);
        for (const TopoDS_Wire& w : wires) bb.Add(all, w);
        BRepLib_FindSurface plane(all, tol * 10.0, Standard_True);
        if (plane.Found()) {
          BRepBuilderAPI_MakeFace mk(plane.Surface(), wires[0], Standard_True);
          for (size_t k = 1; k < wires.size() && mk.IsDone(); ++k) mk.Add(wires[k]);
          if (mk.IsDone()) made = mk.Face();
        }
      }
      if (made.IsNull()) {
        if (wires.size() > 1) return fail("a face with holes would have to bend");
        BRepOffsetAPI_MakeFilling fill;
        for (TopExp_Explorer ex(wires[0], TopAbs_EDGE); ex.More(); ex.Next()) fill.Add(TopoDS::Edge(ex.Current()), GeomAbs_C0);
        fill.Build();
        if (!fill.IsDone()) return fail("a face can't bend to meet the moved faces");
        made = TopoDS::Face(fill.Shape());
      }
      ShapeFix_Face fix(made);
      fix.Perform();
      sew.Add(fix.Face());
    }
    sew.Perform();
    const TopoDS_Shape sewn = sew.SewedShape();
    TopoDS_Shell shell;
    int shells = 0;
    for (TopExp_Explorer ex(sewn, TopAbs_SHELL); ex.More(); ex.Next(), ++shells) shell = TopoDS::Shell(ex.Current());
    if (shells != 1 || sew.NbFreeEdges() > 0) return fail("the moved faces and the rest don't close into a body");
    BRepBuilderAPI_MakeSolid mk(shell);
    if (!mk.IsDone()) return fail("the moved faces and the rest don't close into a body");
    ShapeFix_Solid fix(mk.Solid());
    fix.Perform();
    const TopoDS_Shape solid = fix.Shape();
    BRepCheck_Analyzer check(solid);
    if (!check.IsValid() || !(volume_of(solid) > 1e-9)) return fail("the moved faces and the rest don't close into a body");
    return put(out, merge_near_coplanar(solid, 1e-6));
  });
}

int sk_offset_faces_way(const SkShape* s, const uint32_t* ids, size_t n, double distance, int way, SkShape** out) {
  return guard([&] {
    if (n == 0) return fail("no faces to offset");
    if (distance == 0.0) return fail("offset distance is zero");
    TopTools_IndexedMapOfShape map;
    TopExp::MapShapes(s->shape, TopAbs_FACE, map);
    std::vector<TopoDS_Face> faces;
    for (size_t i = 0; i < n; ++i) {
      if (ids[i] >= uint32_t(map.Extent())) return fail("no such face");
      faces.push_back(TopoDS::Face(map(int(ids[i]) + 1)));
    }
    // One way of moving the faces (the order to try them and whether a result is believable are decided in Rust):
    // 0 with the fillets running along them riding along, 1 a plain offset, 2 past where they'd shrink to nothing,
    // 3 inward trim across angled or chamfered neighbours.
    TopoDS_Shape r;
    if (way == 0) r = offset_keeping_fillets(s->shape, faces, distance);
    else if (way == 1) {
      r = offset_some(s->shape, faces, distance);
      if (r.IsNull() && !stop_now() && int(faces.size()) == map.Extent()) r = offset_whole_solid(s->shape, distance);
    } else if (way == 2) r = offset_past_collapse(s->shape, faces, distance);
    else if (way == 3) r = offset_inward_trim(s->shape, faces, distance);
    else return fail("no such offset method");
    if (stop_now()) return fail(g_cancel.load() ? "canceled" : "stopped: it took longer than its time limit");
    if (r.IsNull()) return fail("offset failed for this distance");
    return put(out, r);
  });
}

}  // extern "C"

namespace {

// The plane of a flat wall.
bool wall_plane(const TopoDS_Face& w, gp_Pln& out) {
  BRepAdaptor_Surface ad(w, Standard_False);
  if (ad.GetType() != GeomAbs_Plane) return false;
  out = ad.Plane();
  return true;
}

// The point where three planes meet; false when two of them are (nearly) parallel.
bool three_planes(const gp_Pln& a, const gp_Pln& b, const gp_Pln& c, gp_Pnt& out) {
  const gp_Vec n1(a.Axis().Direction()), n2(b.Axis().Direction()), n3(c.Axis().Direction());
  const double d1 = n1.Dot(gp_Vec(a.Location().XYZ())), d2 = n2.Dot(gp_Vec(b.Location().XYZ())),
               d3 = n3.Dot(gp_Vec(c.Location().XYZ()));
  const gp_Vec c23 = n2.Crossed(n3), c31 = n3.Crossed(n1), c12 = n1.Crossed(n2);
  const double det = n1.Dot(c23);
  if (std::abs(det) < 1e-6) return false;
  out = gp_Pnt(((c23 * d1 + c31 * d2 + c12 * d3) / det).XYZ());
  return true;
}

// The solid between a flat face (straight edges, one outline, flat walls) and its copy moved `distance` along `n`,
// its sides on the walls.
bool planar_wedge(const TopoDS_Face& f, const gp_Dir& n, double distance,
                  const TopTools_IndexedDataMapOfShapeListOfShape& edge_faces, TopoDS_Shape& out) {
  int wires = 0;
  for (TopExp_Explorer ex(f, TopAbs_WIRE); ex.More(); ex.Next()) ++wires;
  if (wires != 1) return false;
  gp_Pnt o;
  gp_Dir fn;
  if (!plane_of(f, o, fn)) return false;
  const gp_Pln moved(o.Translated(gp_Vec(n) * distance), n);
  std::vector<gp_Pnt> corners;
  std::vector<gp_Pln> walls;
  for (BRepTools_WireExplorer ex(BRepTools::OuterWire(f), f); ex.More(); ex.Next()) {
    const TopoDS_Edge& e = ex.Current();
    BRepAdaptor_Curve c(e);
    if (c.GetType() != GeomAbs_Line) return false;
    const int k = edge_faces.FindIndex(e);
    if (k == 0) return false;
    TopoDS_Face wall;
    for (TopTools_ListIteratorOfListOfShape it(edge_faces(k)); it.More(); it.Next())
      if (!it.Value().IsSame(f)) wall = TopoDS::Face(it.Value());
    gp_Pln pl;
    if (wall.IsNull() || !wall_plane(wall, pl)) return false;
    walls.push_back(pl);
    corners.push_back(BRep_Tool::Pnt(ex.CurrentVertex()));
  }
  const size_t m = walls.size();
  if (m < 3 || corners.size() != m) return false;
  BRepBuilderAPI_MakePolygon low, high;
  std::vector<gp_Pnt> there;
  for (size_t i = 0; i < m; ++i) {
    // CurrentVertex is where edge i starts: walls i-1 and i meet there.
    gp_Pnt p;
    if (!three_planes(walls[(i + m - 1) % m], walls[i], moved, p)) return false;
    low.Add(corners[i]);
    high.Add(p);
    there.push_back(p);
  }
  // A side that shrank to nothing or came out the other way round: the face is past where its walls meet, and the wedge
  // would cross over itself.
  for (size_t i = 0; i < m; ++i) {
    const size_t j = (i + 1) % m;
    if (gp_Vec(corners[i], corners[j]).Dot(gp_Vec(there[i], there[j])) <= 1e-12) return false;
  }
  low.Close();
  high.Close();
  if (!low.IsDone() || !high.IsDone()) return false;
  BRepOffsetAPI_ThruSections loft(Standard_True, Standard_True);
  loft.AddWire(low.Wire());
  loft.AddWire(high.Wire());
  loft.Build();
  if (!loft.IsDone()) return false;
  out = loft.Shape();
  return std::abs(volume_of(out)) > 1e-12;
}

}  // namespace

extern "C" {

}  // extern "C"

namespace {

// The surface under a patch, a little wider than the patch and carried on `reach` past it every way, as a face.
bool carried_on(const TopoDS_Face& face, double reach, TopoDS_Face& out) {
  Handle(Geom_Surface) surf = BRep_Tool::Surface(face);
  if (surf.IsNull()) return false;
  double u0, u1, v0, v1, su0, su1, sv0, sv1;
  BRepTools::UVBounds(face, u0, u1, v0, v1);
  surf->Bounds(su0, su1, sv0, sv1);
  // Wider in each parameter by a fifth of the patch (within a closed surface's one turn), kept inside the surface.
  auto widen = [](double& a, double& b, double lo, double hi, bool periodic, double period) {
    double m = 0.2 * (b - a);
    if (periodic) m = std::min(m, (period - (b - a)) / 2.0 - 1e-9);
    if (m < 0.0) m = 0.0;
    a -= m;
    b += m;
    if (!periodic) {
      if (!Precision::IsInfinite(lo)) a = std::max(a, lo);
      if (!Precision::IsInfinite(hi)) b = std::min(b, hi);
    }
  };
  widen(u0, u1, su0, su1, surf->IsUPeriodic(), surf->IsUPeriodic() ? surf->UPeriod() : 0.0);
  widen(v0, v1, sv0, sv1, surf->IsVPeriodic(), surf->IsVPeriodic() ? surf->VPeriod() : 0.0);
  if (!(u1 - u0 > 1e-12) || !(v1 - v0 > 1e-12)) return false;
  Handle(Geom_BoundedSurface) bounded;
  try {
    bounded = GeomConvert::SurfaceToBSplineSurface(new Geom_RectangularTrimmedSurface(surf, u0, u1, v0, v1));
  } catch (const Standard_Failure&) {
    return false;
  }
  if (bounded.IsNull()) return false;
  for (int way = 0; way < 4; ++way) {
    Handle(Geom_BoundedSurface) longer = bounded;
    try {
      GeomLib::ExtendSurfByLength(longer, reach, 1, way < 2 ? Standard_True : Standard_False, (way % 2) ? Standard_True : Standard_False);
      if (!longer.IsNull()) bounded = longer;
    } catch (const Standard_Failure&) {
    }
  }
  BRepBuilderAPI_MakeFace mf(bounded, 1e-6);
  if (!mf.IsDone()) return false;
  out = mf.Face();
  return true;
}

}  // namespace

extern "C" {

}  // extern "C"

namespace {

// Whether face `a` lies on the surface of face `b` (which may reach further than `b` does): nine points of `a`.
bool lies_on(const TopoDS_Face& a, const TopoDS_Face& b) {
  Handle(Geom_Surface) sa = BRep_Tool::Surface(a), sb = BRep_Tool::Surface(b);
  if (sa.IsNull() || sb.IsNull()) return false;
  double u0, u1, v0, v1;
  BRepTools::UVBounds(a, u0, u1, v0, v1);
  ShapeAnalysis_Surface on(sb);
  for (int i = 1; i <= 3; ++i)
    for (int j = 1; j <= 3; ++j) {
      const gp_Pnt p = sa->Value(u0 + (u1 - u0) * i / 4.0, v0 + (v1 - v0) * j / 4.0);
      if (on.Value(on.ValueOfUV(p, 1e-7)).Distance(p) > 1e-6) return false;
    }
  return true;
}

}  // namespace

extern "C" {

// For faces that are each a patch of a larger smooth surface (across every edge lies the same surface again, or a
// flat face the patch ends on): the solid between the patch and the same patch moved `distance` along its normals,
// with walls square to the surface, ending flush with those flat faces. A rib to add when `distance` is positive, a
// groove to cut when it is negative. `found` is 0 when the faces aren't such patches.
int sk_patch_piece(const SkShape* s, const uint32_t* ids, size_t n, double distance, SkShape** piece, int* found) {
  return guard([&] {
    *found = 0;
    // More than this many: left to the other ways, which take any number.
    if (n == 0 || n > 256 || distance == 0.0) return 0;
    const char* cant = "this face can't be offset that far";
    TopTools_IndexedMapOfShape map;
    TopExp::MapShapes(s->shape, TopAbs_FACE, map);
    TopTools_IndexedDataMapOfShapeListOfShape edge_faces;
    TopExp::MapShapesAndAncestors(s->shape, TopAbs_EDGE, TopAbs_FACE, edge_faces);
    struct Patch {
      TopoDS_Face face;
      std::vector<std::pair<TopoDS_Edge, TopoDS_Face>> rims;
    };
    std::vector<Patch> patches;
    for (size_t i = 0; i < n; ++i) {
      if (ids[i] >= uint32_t(map.Extent())) return fail("no such face");
      Patch p{TopoDS::Face(map(int(ids[i]) + 1)), {}};
      if (BRepAdaptor_Surface(p.face).GetType() == GeomAbs_Plane) return 0;
      TopLoc_Location here;
      Handle(Geom_Surface) on = BRep_Tool::Surface(p.face, here);
      int inner = 0;
      for (TopExp_Explorer ex(p.face, TopAbs_EDGE); ex.More(); ex.Next()) {
        const TopoDS_Edge e = TopoDS::Edge(ex.Current());
        if (!edge_faces.Contains(e)) return 0;
        TopoDS_Face other;
        for (TopTools_ListIteratorOfListOfShape it(edge_faces.FindFromKey(e)); it.More(); it.Next())
          if (!it.Value().IsSame(p.face)) other = TopoDS::Face(it.Value());
        if (other.IsNull()) continue;  // the face's own seam
        TopLoc_Location there;
        Handle(Geom_Surface) beside = BRep_Tool::Surface(other, there);
        if ((beside == on && there.IsEqual(here)) || same_surface(p.face, other) || lies_on(other, p.face)) ++inner;
        else if (BRepAdaptor_Surface(other).GetType() == GeomAbs_Plane) p.rims.push_back({e, other});
        else return 0;
      }
      if (inner == 0) return 0;
      patches.push_back(p);
    }
    *found = 1;
    const double reach = 2.0 * std::abs(distance) + 1.0;
    Bnd_Box box;
    BRepBndLib::Add(s->shape, box);
    const double extent = 4.0 * std::sqrt(box.SquareExtent()) + 10.0 * reach;
    TopoDS_Shape all;
    for (const Patch& p : patches) {
      // A point inside the patch (the first of a grid over its parameter box, from the middle outwards, that lies
      // in the face: the middle itself can be in a hole) and the outward normal there.
      double u0, u1, v0, v1;
      BRepTools::UVBounds(p.face, u0, u1, v0, v1);
      BRepTopAdaptor_FClass2d in_face(p.face, 1e-9);
      gp_Pnt mid;
      bool have = false;
      const int grid = 16;
      for (int ring = 0; ring <= grid / 2 && !have; ++ring)
        for (int i = grid / 2 - ring; i <= grid / 2 + ring && !have; ++i)
          for (int j = grid / 2 - ring; j <= grid / 2 + ring && !have; ++j) {
            if (std::max(std::abs(i - grid / 2), std::abs(j - grid / 2)) != ring) continue;
            const gp_Pnt2d uv(u0 + (u1 - u0) * i / grid, v0 + (v1 - v0) * j / grid);
            if (in_face.Perform(uv) != TopAbs_IN) continue;
            mid = BRep_Tool::Surface(p.face)->Value(uv.X(), uv.Y());
            have = true;
          }
      if (!have) return fail(cant);
      gp_Dir out;
      if (!normal_at(p.face, mid, out)) return fail(cant);
      const gp_Pnt inside = mid.Translated(gp_Vec(out) * (distance / 2.0));
      const gp_Pnt level = mid.Translated(gp_Vec(out) * distance);
      auto holds = [&](const TopoDS_Shape& solid) {
        BRepClass3d_SolidClassifier c(solid, inside, 1e-7);
        return c.State() == TopAbs_IN;
      };
      // The patch thickened past the distance, walls square to it.
      TopoDS_Shape zone;
      for (double way : {1.0, -1.0}) {
        BRepOffset_MakeOffset mo;
        mo.Initialize(p.face, way * (distance > 0.0 ? reach : -reach), 1.0e-6, BRepOffset_Skin, Standard_False, Standard_False,
                      GeomAbs_Intersection, Standard_True);
        Handle(SkProgress) progress = new SkProgress();
        mo.MakeOffsetShape(progress->Start());
        if (stop_now()) return fail("canceled");
        if (!mo.IsDone() || mo.Shape().IsNull()) continue;
        TopExp_Explorer so(mo.Shape(), TopAbs_SOLID);
        if (so.More() && BRepCheck_Analyzer(so.Current()).IsValid() && holds(so.Current())) {
          zone = so.Current();
          break;
        }
      }
      if (zone.IsNull()) return fail(cant);
      // Where the patch ends on a flat face its end wall leans with the surface's normal: carried straight out past
      // that face's plane, so that nothing is missing below the plane.
      TopTools_IndexedDataMapOfShapeListOfShape walls;
      TopExp::MapShapesAndAncestors(zone, TopAbs_EDGE, TopAbs_FACE, walls);
      for (const auto& rim : p.rims) {
        gp_Pnt o;
        gp_Dir nd;
        if (!plane_of(rim.second, o, nd) || !walls.Contains(rim.first)) continue;
        for (TopTools_ListIteratorOfListOfShape it(walls.FindFromKey(rim.first)); it.More(); it.Next()) {
          if (it.Value().IsSame(p.face)) continue;
          BRepPrimAPI_MakePrism prism(it.Value(), gp_Vec(nd) * reach);
          if (!prism.IsDone()) continue;
          BRepAlgoAPI_Fuse join(zone, prism.Shape());
          if (join.IsDone() && !join.HasErrors() && !join.Shape().IsNull()) zone = join.Shape();
        }
      }
      // Cut at the patch's surface carried on and moved by the distance; the part beside the patch is the piece.
      TopoDS_Face grown;
      if (!carried_on(p.face, 2.0 * reach, grown)) return fail(cant);
      double g0, g1, h0, h1;
      BRepTools::UVBounds(grown, g0, g1, h0, h1);
      TopoDS_Face moved;
      for (double way : {1.0, -1.0}) {
        Handle(Geom_OffsetSurface) off = new Geom_OffsetSurface(BRep_Tool::Surface(grown), way * distance);
        BRepBuilderAPI_MakeFace mf(off, g0, g1, h0, h1, 1.0e-6);
        if (!mf.IsDone()) continue;
        BRepExtrema_DistShapeShape gap(BRepBuilderAPI_MakeVertex(level).Vertex(), mf.Face());
        if (gap.IsDone() && gap.Value() < std::abs(distance) * 0.5) {
          moved = mf.Face();
          break;
        }
      }
      if (moved.IsNull()) return fail(cant);
      BRepAlgoAPI_Splitter sp;
      TopTools_ListOfShape args, tools;
      args.Append(zone);
      tools.Append(moved);
      sp.SetArguments(args);
      sp.SetTools(tools);
      sp.Build();
      if (!sp.IsDone() || sp.HasErrors()) return fail(cant);
      TopoDS_Shape part;
      int parts = 0;
      for (TopExp_Explorer so(sp.Shape(), TopAbs_SOLID); so.More(); so.Next(), ++parts)
        if (holds(so.Current())) part = so.Current();
      if (part.IsNull() || parts < 2) return fail(cant);
      // Flush with the flat faces the patch ends on.
      for (const auto& rim : p.rims) {
        gp_Pnt o;
        gp_Dir nd;
        if (!plane_of(rim.second, o, nd)) continue;
        BRepBuilderAPI_MakeFace wide(gp_Pln(o, nd), -extent, extent, -extent, extent);
        if (!wide.IsDone()) return fail(cant);
        BRepPrimAPI_MakeHalfSpace beyond(wide.Face(), o.Translated(gp_Vec(nd)));
        BRepAlgoAPI_Cut trim(part, beyond.Solid());
        if (!trim.IsDone() || trim.HasErrors() || trim.Shape().IsNull()) return fail(cant);
        part = trim.Shape();
      }
      if (!(volume_of(part) > 1e-9)) return fail(cant);
      if (all.IsNull()) {
        all = part;
      } else {
        BRepAlgoAPI_Fuse join(all, part);
        if (!join.IsDone() || join.HasErrors()) return fail(cant);
        all = join.Shape();
      }
    }
    return put(piece, all);
  });
}

// Flat faces whose every bordering face is a wall running along the face's normal (a bolt head's top, a boss's end):
// moving them is the body with a prism of each face added (outwards) or taken away (inwards). Nothing else of the
// body is touched, so a thread or other heavy detail elsewhere costs nothing (#141). Fails (for the general ways to
// try) unless the prisms add or remove exactly their own volume: no overlap with other material, no step in a wall.
int sk_offset_planar_walls(const SkShape* s, const uint32_t* ids, size_t n, double distance, SkShape** out) {
  return guard([&] {
    if (n == 0 || n > 256) return fail("pick 1 to 256 faces");
    if (distance == 0.0) return fail("offset distance is zero");
    TopTools_IndexedMapOfShape map;
    TopExp::MapShapes(s->shape, TopAbs_FACE, map);
    TopTools_IndexedDataMapOfShapeListOfShape edge_faces;
    TopExp::MapShapesAndAncestors(s->shape, TopAbs_EDGE, TopAbs_FACE, edge_faces);
    std::vector<TopoDS_Face> faces;
    for (size_t i = 0; i < n; ++i) {
      if (ids[i] >= uint32_t(map.Extent())) return fail("no such face");
      faces.push_back(TopoDS::Face(map(int(ids[i]) + 1)));
    }
    TopoDS_Compound prisms;
    BRep_Builder bb;
    bb.MakeCompound(prisms);
    double expected = 0.0;
    for (const TopoDS_Face& f : faces) {
      gp_Pnt o;
      gp_Dir nd;
      if (!plane_of(f, o, nd)) return fail("not a flat face");
      bool along = true;
      for (TopExp_Explorer ex(f, TopAbs_EDGE); ex.More() && along; ex.Next()) {
        const TopoDS_Edge e = TopoDS::Edge(ex.Current());
        if (BRep_Tool::Degenerated(e)) continue;
        const int k = edge_faces.FindIndex(e);
        if (k == 0) return fail("an edge with no neighbour");
        for (TopTools_ListIteratorOfListOfShape it(edge_faces(k)); it.More(); it.Next()) {
          const TopoDS_Face wall = TopoDS::Face(it.Value());
          if (wall.IsSame(f)) continue;
          for (const TopoDS_Face& g : faces)
            if (wall.IsSame(g)) return fail("picked faces meet");
          double a, b;
          Handle(Geom2d_Curve) pc = BRep_Tool::CurveOnSurface(e, wall, a, b);
          if (pc.IsNull()) return fail("an edge without its place on the wall");
          BRepGProp_Face gf(wall);
          for (int t = 0; t <= 4; ++t) {
            const gp_Pnt2d uv = pc->Value(a + (b - a) * t / 4.0);
            gp_Pnt p;
            gp_Vec wn;
            gf.Normal(uv.X(), uv.Y(), p, wn);
            if (wn.Magnitude() <= 1e-12) return fail("a wall without a normal");
            if (std::abs(gp_Dir(wn).Dot(nd)) > 1e-7) along = false;
          }
        }
      }
      if (along) {
        BRepPrimAPI_MakePrism prism(f, gp_Vec(nd) * distance);
        prism.Build();
        if (!prism.IsDone()) return fail("prism failed");
        bb.Add(prisms, prism.Shape());
        GProp_GProps props;
        BRepGProp::SurfaceProperties(f, props);
        expected += props.Mass() * std::abs(distance);
        continue;
      }
      // Flat walls at any angle (a hexagon's sides): each corner slides along the line where its two walls meet, to
      // the moved plane; the wedge between the face and its moved copy is what's added or taken away.
      TopoDS_Shape wedge;
      if (!planar_wedge(f, nd, distance, edge_faces, wedge)) return fail("the walls aren't all flat");
      bb.Add(prisms, wedge);
      expected += std::abs(volume_of(wedge));
    }
    TopoDS_Shape r;
    if (distance > 0) {
      BRepAlgoAPI_Fuse op(s->shape, prisms);
      if (!op.IsDone() || op.HasErrors()) return fail("union failed");
      r = merged_result(op);
    } else {
      BRepAlgoAPI_Cut op(s->shape, prisms);
      if (!op.IsDone() || op.HasErrors()) return fail("cut failed");
      r = merged_result(op);
    }
    if (stop_now()) return fail(g_cancel.load() ? "canceled" : "stopped: it took longer than its time limit");
    if (r.IsNull()) return fail("offset failed");
    int solids = 0;
    for (TopExp_Explorer ex(r, TopAbs_SOLID); ex.More(); ex.Next()) ++solids;
    if (solids != 1) return fail("the body would come apart");
    const double before = volume_of(s->shape), after = volume_of(r);
    const double change = distance > 0 ? after - before : before - after;
    if (std::abs(change - expected) > 1e-6 * std::max(1.0, before)) return fail("the faces' prisms meet other material");
    BRepCheck_Analyzer check(r);
    if (!check.IsValid()) return fail("offset failed");
    return put(out, r);
  });
}

// The largest tolerance of the shape's faces, edges and corners: how far apart its parts may lie where they meet.
int sk_max_tolerance(const SkShape* s, double* out) {
  return guard([&] {
    ShapeAnalysis_ShapeTolerance t;
    *out = t.Tolerance(s->shape, 1);
    return 0;
  });
}

// The solids of a shape, each on its own.
int sk_solids(const SkShape* s, SkShape*** out, size_t* count) {
  return guard([&] {
    *out = nullptr;
    *count = 0;
    std::vector<TopoDS_Shape> parts;
    for (TopExp_Explorer ex(s->shape, TopAbs_SOLID); ex.More(); ex.Next()) parts.push_back(ex.Current());
    if (parts.empty()) return 0;
    auto arr = new SkShape*[parts.size()];
    for (size_t i = 0; i < parts.size(); ++i) arr[i] = new SkShape{parts[i]};
    *out = arr;
    *count = parts.size();
    return 0;
  });
}

// The edges of a shape with the given indices, each on its own and in that order (the shape is walked once for all).
int sk_edges(const SkShape* s, const uint32_t* ids, size_t n, SkShape*** out, size_t* count) {
  return guard([&] {
    *out = nullptr;
    *count = 0;
    if (n == 0) return 0;
    TopTools_IndexedMapOfShape map;
    TopExp::MapShapes(s->shape, TopAbs_EDGE, map);
    for (size_t i = 0; i < n; ++i)
      if (ids[i] >= uint32_t(map.Extent())) return fail("no such edge");
    auto arr = new SkShape*[n];
    for (size_t i = 0; i < n; ++i) arr[i] = new SkShape{map(int(ids[i]) + 1)};
    *out = arr;
    *count = n;
    return 0;
  });
}

// Cuts a solid with the plane through (ox, oy, oz) with normal (nx, ny, nz); returns the pieces.
int sk_split_plane(const SkShape* s, double ox, double oy, double oz, double nx, double ny, double nz, SkShape*** out, size_t* count) {
  return guard([&] {
    *out = nullptr;
    *count = 0;
    gp_Vec nv(nx, ny, nz);
    if (nv.Magnitude() <= 0.0) return fail("split plane has no normal");
    Bnd_Box box;
    BRepBndLib::Add(s->shape, box);
    if (box.IsVoid()) return fail("nothing to split");
    double size = std::sqrt(box.SquareExtent()) * 2.0 + 1.0;
    gp_Pln pln(gp_Pnt(ox, oy, oz), gp_Dir(nv));
    BRepBuilderAPI_MakeFace mf(pln, -size, size, -size, size);
    if (!mf.IsDone()) return fail("split plane failed");
    BRepAlgoAPI_Splitter sp;
    TopTools_ListOfShape args, tools;
    args.Append(s->shape);
    tools.Append(mf.Face());
    sp.SetArguments(args);
    sp.SetTools(tools);
    sp.Build();
    if (!sp.IsDone() || sp.HasErrors()) return fail("split failed");
    std::vector<TopoDS_Shape> parts;
    for (TopExp_Explorer ex(sp.Shape(), TopAbs_SOLID); ex.More(); ex.Next()) parts.push_back(ex.Current());
    if (parts.size() < 2) return fail("the plane doesn't cut this body");
    auto arr = new SkShape*[parts.size()];
    for (size_t i = 0; i < parts.size(); ++i) arr[i] = new SkShape{parts[i]};
    *out = arr;
    *count = parts.size();
    return 0;
  });
}

}  // extern "C"

namespace {

// The face's surface grown past its edges, far enough to run through everything within `reach` of `c`: whole
// cylinders, cones (one side of the tip), spheres and tori; free-form surfaces carry on smoothly.
bool grown_face(const TopoDS_Face& face, const gp_Pnt& c, double reach, TopoDS_Face& out) {
  BRepAdaptor_Surface ad(face, Standard_True);
  const double size = reach * 2.0 + 1.0;
  switch (ad.GetType()) {
    case GeomAbs_Plane: {
      gp_Pln pl = ad.Plane();
      double u, v;
      ElSLib::Parameters(pl, c, u, v);
      BRepBuilderAPI_MakeFace mf(pl, u - size, u + size, v - size, v + size);
      if (!mf.IsDone()) return false;
      out = mf.Face();
      return true;
    }
    case GeomAbs_Cylinder: {
      gp_Cylinder cy = ad.Cylinder();
      double u, v;
      ElSLib::Parameters(cy, c, u, v);
      BRepBuilderAPI_MakeFace mf(cy, 0.0, 2.0 * M_PI, v - size, v + size);
      if (!mf.IsDone()) return false;
      out = mf.Face();
      return true;
    }
    case GeomAbs_Cone: {
      gp_Cone co = ad.Cone();
      double u, v;
      ElSLib::Parameters(co, c, u, v);
      const double tip = -co.RefRadius() / std::sin(co.SemiAngle());
      double lo = v - size, hi = v + size;
      const bool above = (ad.FirstVParameter() + ad.LastVParameter()) / 2.0 > tip;
      if (above) lo = std::max(lo, tip);
      else hi = std::min(hi, tip);
      if (hi - lo < 1e-9) return false;
      BRepBuilderAPI_MakeFace mf(co, 0.0, 2.0 * M_PI, lo, hi);
      if (!mf.IsDone()) return false;
      out = mf.Face();
      return true;
    }
    case GeomAbs_Sphere: {
      BRepBuilderAPI_MakeFace mf(ad.Sphere());
      if (!mf.IsDone()) return false;
      out = mf.Face();
      return true;
    }
    case GeomAbs_Torus: {
      BRepBuilderAPI_MakeFace mf(ad.Torus());
      if (!mf.IsDone()) return false;
      out = mf.Face();
      return true;
    }
    default: break;
  }
  Handle(Geom_Surface) surf = BRep_Tool::Surface(face);
  if (Handle(Geom_RectangularTrimmedSurface) t = Handle(Geom_RectangularTrimmedSurface)::DownCast(surf); !t.IsNull())
    surf = t->BasisSurface();
  double u0, u1, v0, v1;
  BRepTools::UVBounds(face, u0, u1, v0, v1);
  Handle(Geom_BoundedSurface) bounded = Handle(Geom_BoundedSurface)::DownCast(surf);
  if (bounded.IsNull()) {
    // Swept surfaces: as they are, cut to a finite patch, then grown as B-splines.
    double su0, su1, sv0, sv1;
    surf->Bounds(su0, su1, sv0, sv1);
    if (Precision::IsInfinite(su0)) su0 = u0 - size;
    if (Precision::IsInfinite(su1)) su1 = u1 + size;
    if (Precision::IsInfinite(sv0)) sv0 = v0 - size;
    if (Precision::IsInfinite(sv1)) sv1 = v1 + size;
    bounded = new Geom_RectangularTrimmedSurface(surf, su0, su1, sv0, sv1);
    if (surf->IsUPeriodic() || surf->IsVPeriodic()) {
      BRepBuilderAPI_MakeFace mf(bounded, 1e-6);
      if (!mf.IsDone()) return false;
      out = mf.Face();
      return true;
    }
  }
  for (int way = 0; way < 4; ++way) {
    const Standard_Boolean in_u = way < 2 ? Standard_True : Standard_False;
    const bool closed = in_u ? (bounded->IsUClosed() || bounded->IsUPeriodic()) : (bounded->IsVClosed() || bounded->IsVPeriodic());
    if (closed) continue;
    Handle(Geom_BoundedSurface) longer = bounded;
    try {
      GeomLib::ExtendSurfByLength(longer, reach, 1, in_u, (way % 2) ? Standard_True : Standard_False);
      if (!longer.IsNull()) bounded = longer;
    } catch (const Standard_Failure&) {
    }
  }
  BRepBuilderAPI_MakeFace mf(bounded, 1e-6);
  if (!mf.IsDone()) return false;
  out = mf.Face();
  return true;
}

int put_solids(const TopoDS_Shape& shape, SkShape*** out, size_t* count) {
  std::vector<TopoDS_Shape> parts;
  for (TopExp_Explorer ex(shape, TopAbs_SOLID); ex.More(); ex.Next()) parts.push_back(ex.Current());
  auto arr = new SkShape*[parts.size()];
  for (size_t i = 0; i < parts.size(); ++i) arr[i] = new SkShape{parts[i]};
  *out = arr;
  *count = parts.size();
  return 0;
}

}  // namespace

extern "C" {

// A face's outward normal at the points of its surface nearest `pts`, and how it curves along `dirs` there (positive
// towards the normal).
int sk_face_at(const SkShape* s, uint32_t face, const double* pts, const double* dirs, size_t n, double* normals, double* curves) {
  return guard([&] {
    TopoDS_Shape sub;
    if (!sub_shape(s->shape, 1, face, sub)) return fail("no such face");
    const TopoDS_Face f = TopoDS::Face(sub);
    Handle(Geom_Surface) surf = BRep_Tool::Surface(f);
    if (surf.IsNull()) return fail("the face has no surface");
    ShapeAnalysis_Surface nearest(surf);
    const double sign = f.Orientation() == TopAbs_REVERSED ? -1.0 : 1.0;
    for (size_t i = 0; i < n; ++i) {
      gp_Pnt2d uv = nearest.ValueOfUV(gp_Pnt(pts[3 * i], pts[3 * i + 1], pts[3 * i + 2]), 1e-6);
      GeomLProp_SLProps props(surf, uv.X(), uv.Y(), 2, 1e-9);
      if (!props.IsNormalDefined()) return fail("the face has no normal there");
      gp_Vec nv(props.Normal());
      nv *= sign;
      normals[3 * i] = nv.X(); normals[3 * i + 1] = nv.Y(); normals[3 * i + 2] = nv.Z();
      // Normal curvature: the second fundamental form over the first, along the direction in the tangent plane.
      const gp_Vec du = props.D1U(), dv = props.D1V();
      gp_Vec d(dirs[3 * i], dirs[3 * i + 1], dirs[3 * i + 2]);
      const double e = du.Dot(du), g = dv.Dot(dv), m = du.Dot(dv), det = e * g - m * m;
      curves[i] = 0.0;
      if (det > 1e-18) {
        const double a = d.Dot(du), b = d.Dot(dv);
        const double x = (a * g - b * m) / det, y = (b * e - a * m) / det;
        const double first = e * x * x + 2.0 * m * x * y + g * y * y;
        const double second = nv.Dot(props.D2U()) * x * x + 2.0 * nv.Dot(props.DUV()) * x * y + nv.Dot(props.D2V()) * y * y;
        if (first > 1e-18) curves[i] = second / first;
      }
    }
    return 0;
  });
}

// The solids a shape falls into when cut by a face's surface, grown past its edges (one, whole, if it misses).
int sk_split_face(const SkShape* s, const SkShape* tool, uint32_t face, SkShape*** out, size_t* count) {
  return guard([&] {
    *out = nullptr;
    *count = 0;
    TopoDS_Shape sub;
    if (!sub_shape(tool->shape, 1, face, sub)) return fail("no such face");
    Bnd_Box box;
    BRepBndLib::Add(s->shape, box);
    if (box.IsVoid()) return fail("nothing to split");
    double x0, y0, z0, x1, y1, z1;
    box.Get(x0, y0, z0, x1, y1, z1);
    TopoDS_Face grown;
    if (!grown_face(TopoDS::Face(sub), gp_Pnt((x0 + x1) / 2, (y0 + y1) / 2, (z0 + z1) / 2), std::sqrt(box.SquareExtent()), grown))
      return fail("that face's surface can't be carried on");
    BRepAlgoAPI_Splitter sp;
    TopTools_ListOfShape args, tools;
    args.Append(s->shape);
    tools.Append(grown);
    sp.SetArguments(args);
    sp.SetTools(tools);
    sp.SetFuzzyValue(1e-6);
    sp.Build();
    if (!sp.IsDone() || sp.HasErrors()) return fail("split failed");
    return put_solids(sp.Shape(), out, count);
  });
}

}  // extern "C"

extern "C" {

// A copy of one face of a shape, as its own shape (for lofting or sweeping a body's face).
int sk_face_shape(const SkShape* s, uint32_t face, SkShape** out) {
  return guard([&] {
    TopoDS_Face f;
    if (!face_at(s->shape, face, f)) return fail("no such face");
    return put(out, f);
  });
}

}  // extern "C"

namespace {

// Whether the line through `p` along `d` meets `face` first at `p`, coming from the plane through `q` square to `d`:
// 1 yes, 0 no (another hit is nearer that plane), -1 when a hit on the plane's other side is just as far.
int nearest_hit(IntCurvesFace_Intersector& hits, const gp_Pnt& p, const gp_Pnt& q, const gp_Dir& d, double reach) {
  const double tol = 1e-6 * reach, own = gp_Vec(q, p).Dot(gp_Vec(d));
  hits.Perform(gp_Lin(p, d), -2.0 * reach, 2.0 * reach);
  if (!hits.IsDone()) return 1;
  for (int i = 1; i <= hits.NbPnt(); ++i) {
    const double t = own + hits.WParameter(i);
    if (std::abs(t) < std::abs(own) - tol) return 0;
    if (std::abs(std::abs(t) - std::abs(own)) <= tol && t * own < 0.0 && std::abs(own) > tol) return -1;
  }
  return 1;
}

// `tool` swept both ways along `d` and cut against `face`: the cut's edges, as far as they are where the lines from
// the tool first meet the face, are added to `cut`. False (with the error set) when the tool's plane runs through the
// face so that both sides are equally near.
bool straight_onto(const TopoDS_Face& face, const TopoDS_Edge& tool, const gp_Dir& d, double reach, TopTools_ListOfShape& cut) {
  BRepAdaptor_Curve from(tool);
  const gp_Pnt q = from.Value(from.FirstParameter());
  gp_Trsf back;
  back.SetTranslation(gp_Vec(d) * -reach);
  BRepBuilderAPI_Transform moved(tool, back, Standard_True);
  BRepPrimAPI_MakePrism wall(moved.Shape(), gp_Vec(d) * (2.0 * reach));
  if (!wall.IsDone()) return true;
  // With their curves in the face's own parameters, so the pieces of the face on both sides of a cut agree on it.
  BRepAlgoAPI_Section sec(wall.Shape(), face, Standard_False);
  sec.Approximation(Standard_True);
  sec.ComputePCurveOn2(Standard_True);
  sec.Build();
  if (!sec.IsDone()) return true;
  IntCurvesFace_Intersector hits(face, 1e-7);
  Handle(Geom_Surface) surf = BRep_Tool::Surface(face);
  const int n = 9;
  for (TopExp_Explorer ex(sec.Shape(), TopAbs_EDGE); ex.More(); ex.Next()) {
    const TopoDS_Edge e = TopoDS::Edge(ex.Current());
    double first, last;
    Handle(Geom_Curve) c = BRep_Tool::Curve(e, first, last);
    if (c.IsNull() || last - first < 1e-12) continue;
    auto kept = [&](double u) { return nearest_hit(hits, c->Value(u), q, d, reach); };
    double at[n];
    bool keep[n];
    int count = 0;
    for (int i = 0; i < n; ++i) {
      at[i] = first + (last - first) * (i + 0.5) / n;
      const int k = kept(at[i]);
      if (k < 0) {
        set_error("move the sketch off the body to project it");
        return false;
      }
      keep[i] = k == 1;
      count += keep[i] ? 1 : 0;
    }
    if (count == n) {
      cut.Append(e);
      continue;
    }
    // Partly near: each kept run, out to where the answer changes.
    auto change = [&](double in, double out) {
      for (int i = 0; i < 40 && std::abs(out - in) > 1e-7 * (last - first); ++i) {
        const double mid = (in + out) / 2.0;
        (kept(mid) == 1 ? in : out) = mid;
      }
      return in;
    };
    for (int i = 0; i < n; ++i) {
      if (!keep[i]) continue;
      int j = i;
      while (j + 1 < n && keep[j + 1]) ++j;
      const double a = i == 0 ? first : change(at[i], at[i - 1]), b = j == n - 1 ? last : change(at[j], at[j + 1]);
      if (b - a > 1e-9) {
        double f2, l2;
        Handle(Geom2d_Curve) on = BRep_Tool::CurveOnSurface(e, face, f2, l2);
        TopoDS_Edge part;
        if (!on.IsNull()) {
          BRepBuilderAPI_MakeEdge mk(on, surf, a, b);
          if (mk.IsDone() && BRepLib::BuildCurves3d(mk.Edge())) part = mk.Edge();
        }
        if (part.IsNull()) {
          BRepBuilderAPI_MakeEdge mk(c, a, b);
          if (mk.IsDone()) part = mk.Edge();
        }
        if (!part.IsNull()) cut.Append(part);
      }
      i = j;
    }
  }
  return true;
}

}  // namespace

extern "C" {

// Project as Edge: the tools' edges projected onto one face (only what lands on it) and imprinted there, splitting
// the face; the body keeps its volume. `edge[i]` < 0 takes every edge of tools[i], else only that edge. A tool goes
// along the face's normal, or, when `dirs` holds a line for it (3 numbers per tool, NaN for none) and the face isn't
// flat, straight along that line to where it first meets the face.
int sk_imprint(const SkShape* s, uint32_t face, const SkShape* const* tools, const int64_t* edge, const double* dirs, size_t n,
               SkShape** out) {
  return guard([&] {
    TopoDS_Face f;
    if (!face_at(s->shape, face, f)) return fail("no such face");
    const bool flat = BRepAdaptor_Surface(f).GetType() == GeomAbs_Plane;
    Bnd_Box box;
    BRepBndLib::Add(s->shape, box);
    TopTools_IndexedMapOfShape edges;
    TopTools_ListOfShape args, cut;
    for (size_t i = 0; i < n; ++i) {
      TopTools_IndexedMapOfShape own;
      TopExp::MapShapes(tools[i]->shape, TopAbs_EDGE, own);
      if (edge[i] >= own.Extent()) return fail("no such edge");
      const double* d = dirs + 3 * i;
      const bool along = !flat && std::isfinite(d[0]) && std::isfinite(d[1]) && std::isfinite(d[2]);
      Bnd_Box both = box;
      if (along) BRepBndLib::Add(tools[i]->shape, both);
      if (along && both.IsVoid()) return fail("nothing to project");
      const double reach = along ? 2.0 * std::sqrt(both.SquareExtent()) + 1.0 : 0.0;
      for (int k = 1; k <= own.Extent(); ++k) {
        if (edge[i] >= 0 && k != int(edge[i]) + 1) continue;
        if (!along) {
          edges.Add(own(k));
        } else if (!straight_onto(f, TopoDS::Edge(own(k)), gp_Dir(d[0], d[1], d[2]), reach, cut)) {
          return 1;
        }
      }
    }
    if (edges.Extent() == 0 && cut.IsEmpty()) return fail(n == 0 ? "nothing to project" : "nothing lands on that face");
    if (edges.Extent() > 0) {
      BRepOffsetAPI_NormalProjection proj(f);
      for (int i = 1; i <= edges.Extent(); ++i) proj.Add(edges(i));
      proj.Build();
      if (!proj.IsDone()) return fail("projection failed");
      for (TopExp_Explorer ex(proj.Projection(), TopAbs_EDGE); ex.More(); ex.Next()) cut.Append(ex.Current());
    }
    if (cut.IsEmpty()) return fail("nothing lands on that face");
    args.Append(s->shape);
    BRepAlgoAPI_Splitter sp;
    sp.SetArguments(args);
    sp.SetTools(cut);
    sp.Build();
    if (!sp.IsDone() || sp.HasErrors()) return fail("imprint failed");
    // One solid in, one solid out (the splitter wraps it in a compound).
    TopExp_Explorer solid(sp.Shape(), TopAbs_SOLID);
    if (!solid.More()) return fail("imprint lost the body");
    TopoDS_Shape result = solid.Current();
    solid.Next();
    if (solid.More()) result = sp.Shape();
    // A cut across a closed face can leave the face's seam as an edge between two of its pieces: those two become
    // one again. Every other edge stays.
    TopTools_MapOfShape seams;
    for (TopExp_Explorer ex(f, TopAbs_EDGE); ex.More(); ex.Next()) {
      if (!BRep_Tool::IsClosed(TopoDS::Edge(ex.Current()), f)) continue;
      const TopTools_ListOfShape& now = sp.Modified(ex.Current());
      if (now.IsEmpty()) seams.Add(ex.Current());
      for (TopTools_ListIteratorOfListOfShape it(now); it.More(); it.Next()) seams.Add(it.Value());
    }
    // Only those two are given to the merge, so that the cut edges around them stay.
    TopTools_IndexedDataMapOfShapeListOfShape beside;
    TopExp::MapShapesAndAncestors(result, TopAbs_EDGE, TopAbs_FACE, beside);
    for (TopTools_MapIteratorOfMapOfShape it(seams); it.More(); it.Next()) {
      if (!beside.Contains(it.Value())) continue;
      const TopTools_ListOfShape& two = beside.FindFromKey(it.Value());
      if (two.Extent() != 2 || two.First().IsSame(two.Last())) continue;
      BRep_Builder bb;
      TopoDS_Compound pair;
      bb.MakeCompound(pair);
      bb.Add(pair, two.First());
      bb.Add(pair, two.Last());
      ShapeUpgrade_UnifySameDomain unify(pair, Standard_False, Standard_True, Standard_False);
      unify.Build();
      TopExp_Explorer one(unify.Shape(), TopAbs_FACE);
      if (!one.More()) continue;
      const TopoDS_Shape merged = one.Current();
      one.Next();
      if (one.More()) continue;
      BRepTools_ReShape swap;
      swap.Replace(two.First(), merged.Oriented(two.First().Orientation()));
      swap.Remove(two.Last());
      const TopoDS_Shape whole = swap.Apply(result);
      const double v = volume_of(result);
      if (BRepCheck_Analyzer(whole).IsValid() && std::abs(volume_of(whole) - v) <= 1e-6 * (1.0 + std::abs(v))) result = whole;
      break;
    }
    return put(out, result);
  });
}

// A solid through the outer boundaries of planar faces, in order (holes are ignored).
int sk_loft(const SkShape* const* faces, size_t n, SkShape** out);

// A loft with straight (ruled) walls between the profiles instead of smooth ones.
int sk_loft_ruled(const SkShape* const* faces, size_t n, int ruled, SkShape** out);

int sk_loft(const SkShape* const* faces, size_t n, SkShape** out) { return sk_loft_ruled(faces, n, 0, out); }

int sk_loft_ruled(const SkShape* const* faces, size_t n, int ruled, SkShape** out) {
  return guard([&] {
    if (n < 2) return fail("loft needs at least two profiles");
    BRepOffsetAPI_ThruSections mk(Standard_True, ruled ? Standard_True : Standard_False, 1e-6);
    for (size_t i = 0; i < n; ++i) {
      TopExp_Explorer ex(faces[i]->shape, TopAbs_FACE);
      if (!ex.More()) return fail("a loft profile isn't a face");
      TopoDS_Wire w = BRepTools::OuterWire(TopoDS::Face(ex.Current()));
      if (w.IsNull()) return fail("a loft profile has no boundary");
      mk.AddWire(w);
    }
    mk.CheckCompatibility(Standard_True);
    mk.Build();
    if (!mk.IsDone()) return fail("loft failed");
    BRepCheck_Analyzer check(mk.Shape());
    if (!check.IsValid()) return fail("loft made an invalid solid (do the profiles cross?)");
    return put(out, mk.Shape());
  });
}

// Sweeps a face along a path made of connected planar curves (encoded as in curve_edge).
int sk_sweep(const SkShape* face, const double* plane, const int* kinds, const double* data, size_t n, SkShape** out) {
  return guard([&] {
    gp_Dir nd, xd;
    if (!plane_dirs(plane, nd, xd)) return fail("bad path plane");
    TopTools_ListOfShape edges;
    size_t off = 0;
    for (size_t i = 0; i < n; ++i) {
      TopoDS_Edge e;
      bool ok = false;
      if (!curve_edge(kinds[i], data, off, nd, xd, e, ok)) return fail("unknown curve kind");
      if (ok) edges.Append(e);
    }
    if (edges.IsEmpty()) return fail("the path is empty");
    BRepBuilderAPI_MakeWire mw;
    mw.Add(edges);
    if (!mw.IsDone()) return fail("the path isn't one connected chain");
    BRepOffsetAPI_MakePipe mk(mw.Wire(), face->shape);
    mk.Build();
    if (!mk.IsDone()) return fail("sweep failed");
    BRepCheck_Analyzer check(mk.Shape());
    if (!check.IsValid()) return fail("sweep made an invalid solid (is the path too tight for the profile?)");
    return put(out, mk.Shape());
  });
}

}  // extern "C"

namespace {

// Sweep with its settings: orientation (square to the path, or parallel to the profile), mitred or round corners,
// and a twist (radians) and end scale applied to sections laid along the path, then lofted through. Holes in the
// profile are swept the same way and cut out. With `at`, the profile belongs at that vertex of the path, whatever is
// nearest, and the whole path is swept from there.
int sweep_spine(const TopoDS_Shape& face, const TopoDS_Wire& spine, const TopoDS_Vertex& at, double twist, double scale,
                int parallel, int round, SkShape** out) {
  int spine_edges = 0;
  for (TopExp_Explorer ex(spine, TopAbs_EDGE); ex.More(); ex.Next()) ++spine_edges;
  TopExp_Explorer fx(face, TopAbs_FACE);
  if (!fx.More()) return fail("the profile isn't a face");
  const TopoDS_Face prof = TopoDS::Face(fx.Current());
  BRepAdaptor_CompCurve along(spine);
  // The path sampled with the length run so far, to tell how far along it each section is.
  std::vector<std::pair<gp_Pnt, double>> samples;
  {
    const int m = 400;
    double run = 0.0;
    gp_Pnt last = along.Value(along.FirstParameter());
    for (int i = 0; i <= m; ++i) {
      gp_Pnt q = along.Value(along.FirstParameter() + (along.LastParameter() - along.FirstParameter()) * i / m);
      run += q.Distance(last);
      samples.push_back({q, run});
      last = q;
    }
  }
  const double length = samples.back().second;
  auto fraction = [&](const gp_Pnt& c, gp_Vec& dir) {
    size_t best = 0;
    for (size_t i = 1; i < samples.size(); ++i)
      if (samples[i].first.SquareDistance(c) < samples[best].first.SquareDistance(c)) best = i;
    const size_t a = best > 0 ? best - 1 : 0, b = std::min(best + 1, samples.size() - 1);
    dir = gp_Vec(samples[a].first, samples[b].first);
    return length > 0.0 ? samples[best].second / length : 0.0;
  };
  const bool plain = std::abs(twist) < 1e-12 && std::abs(scale - 1.0) < 1e-12;
  auto sweep_wire = [&](const TopoDS_Wire& w, TopoDS_Shape& res) -> bool {
    BRepOffsetAPI_MakePipeShell mk(spine);
    if (parallel) {
      mk.SetMode(gp_Ax2(gp::Origin(), gp::DZ(), gp::DX()));
    } else {
      mk.SetMode(Standard_False);
    }
    mk.SetTransitionMode(round ? BRepBuilderAPI_RoundCorner : BRepBuilderAPI_RightCorner);
    if (at.IsNull()) mk.Add(w, Standard_False, Standard_False);
    else mk.Add(w, at, Standard_False, Standard_False);
    if (plain) {
      mk.Build();
      if (!mk.IsDone() || !mk.MakeSolid()) return false;
      res = mk.Shape();
      return true;
    }
    const int count = std::clamp(8 + int(std::abs(twist) * 180.0 / M_PI / 10.0) + 4 * spine_edges, 8, 96);
    TopTools_ListOfShape secs;
    mk.Simulate(count, secs);
    if (secs.Extent() < 2) return false;
    BRepOffsetAPI_ThruSections loft(Standard_True, Standard_False);
    // Simulate can repeat a section (at the path's end); a repeat would make the loft fail.
    std::optional<gp_Pnt> prev;
    int added = 0;
    for (TopTools_ListIteratorOfListOfShape it(secs); it.More(); it.Next()) {
      TopoDS_Wire sec;
      for (TopExp_Explorer wx(it.Value(), TopAbs_WIRE); wx.More(); wx.Next()) {
        sec = TopoDS::Wire(wx.Current());
        break;
      }
      if (sec.IsNull()) return false;
      GProp_GProps props;
      BRepGProp::LinearProperties(sec, props);
      const gp_Pnt c = props.CentreOfMass();
      if (prev && prev->Distance(c) < 1e-7 * (1.0 + length)) continue;
      prev = c;
      BRepLib_FindSurface fs(sec, -1, Standard_True);
      Handle(Geom_Plane) pl = fs.Found() ? Handle(Geom_Plane)::DownCast(fs.Surface()) : Handle(Geom_Plane)();
      if (pl.IsNull()) return false;
      gp_Dir axis = pl->Axis().Direction();
      // How far along the path, and the same way round in every section: along it.
      gp_Vec tangent;
      const double t = fraction(c, tangent);
      if (tangent.Magnitude() > 1e-12 && gp_Vec(axis).Dot(tangent) < 0.0) axis.Reverse();
      gp_Trsf turn, size;
      turn.SetRotation(gp_Ax1(c, axis), twist * t);
      size.SetScale(c, 1.0 + (scale - 1.0) * t);
      gp_Trsf both = size;
      both.Multiply(turn);
      loft.AddWire(TopoDS::Wire(BRepBuilderAPI_Transform(sec, both, Standard_True).Shape()));
      ++added;
    }
    if (added < 2) return false;
    loft.Build();
    if (!loft.IsDone()) return false;
    res = loft.Shape();
    return true;
  };
  const TopoDS_Wire outer = BRepTools::OuterWire(prof);
  TopoDS_Shape solid;
  if (!sweep_wire(outer, solid)) return fail("sweep failed with these settings");
  for (TopExp_Explorer wx(prof, TopAbs_WIRE); wx.More(); wx.Next()) {
    if (wx.Current().IsSame(outer)) continue;
    TopoDS_Shape hole;
    if (!sweep_wire(TopoDS::Wire(wx.Current()), hole)) return fail("sweep failed for a hole in the profile");
    BRepAlgoAPI_Cut cut(solid, hole);
    if (!cut.IsDone()) return fail("couldn't cut a hole through the sweep");
    solid = cut.Shape();
  }
  BRepCheck_Analyzer check(solid);
  if (!check.IsValid()) return fail("sweep made an invalid solid (is the path too tight for the profile?)");
  return put(out, solid);
}

// Edges (of any shapes, in any order) joined into one path; a gap of up to a thousandth is closed.
bool path_wire(const SkShape* const* paths, size_t n, TopoDS_Wire& wire) {
  TopTools_ListOfShape edges;
  for (size_t i = 0; i < n; ++i)
    for (TopExp_Explorer ex(paths[i]->shape, TopAbs_EDGE); ex.More(); ex.Next()) {
      if (BRep_Tool::Degenerated(TopoDS::Edge(ex.Current()))) continue;
      edges.Append(ex.Current().Oriented(TopAbs_FORWARD));
    }
  if (edges.IsEmpty()) return false;
  BRepBuilderAPI_MakeWire mw;
  mw.Add(edges);
  if (mw.IsDone()) {
    wire = mw.Wire();
    return true;
  }
  Handle(TopTools_HSequenceOfShape) loose = new TopTools_HSequenceOfShape, wires = new TopTools_HSequenceOfShape;
  for (TopTools_ListIteratorOfListOfShape it(edges); it.More(); it.Next()) loose->Append(it.Value());
  ShapeAnalysis_FreeBounds::ConnectEdgesToWires(loose, 1e-3, Standard_False, wires);
  if (wires->Length() != 1) return false;
  ShapeFix_Wire fix;
  fix.Load(TopoDS::Wire(wires->Value(1)));
  fix.SetPrecision(1e-3);
  fix.FixConnected();
  wire = fix.Wire();
  return !wire.IsNull();
}

// The path with a vertex at its point nearest `p` (one it has already, or the edge there cut in two).
bool vertex_on_path(const TopoDS_Wire& wire, const gp_Pnt& p, TopoDS_Wire& cut, TopoDS_Vertex& at) {
  TopoDS_Vertex probe = BRepBuilderAPI_MakeVertex(p);
  double best = -1.0, param = 0.0;
  TopoDS_Edge edge;
  for (TopExp_Explorer ex(wire, TopAbs_EDGE); ex.More(); ex.Next()) {
    BRepExtrema_DistShapeShape d(ex.Current(), probe);
    if (!d.IsDone() || d.NbSolution() == 0 || (best >= 0.0 && d.Value() >= best)) continue;
    best = d.Value();
    edge = TopoDS::Edge(ex.Current());
    if (d.SupportTypeShape1(1) == BRepExtrema_IsVertex) {
      at = TopoDS::Vertex(d.SupportOnShape1(1));
    } else {
      at.Nullify();
      d.ParOnEdgeS1(1, param);
    }
  }
  if (best < 0.0) return false;
  cut = wire;
  if (!at.IsNull()) return true;
  double t0, t1;
  Handle(Geom_Curve) c = BRep_Tool::Curve(edge, t0, t1);
  if (c.IsNull()) return false;
  const TopoDS_Edge fwd = TopoDS::Edge(edge.Oriented(TopAbs_FORWARD));
  at = BRepBuilderAPI_MakeVertex(c->Value(param));
  BRepBuilderAPI_MakeEdge first(c, TopExp::FirstVertex(fwd), at, t0, param), second(c, at, TopExp::LastVertex(fwd), param, t1);
  if (!first.IsDone() || !second.IsDone()) return false;
  TopTools_ListOfShape edges;
  for (TopExp_Explorer ex(wire, TopAbs_EDGE); ex.More(); ex.Next()) {
    if (ex.Current().IsSame(edge)) {
      edges.Append(first.Edge());
      edges.Append(second.Edge());
    } else {
      edges.Append(ex.Current().Oriented(TopAbs_FORWARD));
    }
  }
  BRepBuilderAPI_MakeWire mw;
  mw.Add(edges);
  if (!mw.IsDone()) return false;
  cut = mw.Wire();
  // The wire may hold its own copy of the vertex.
  for (TopExp_Explorer ex(cut, TopAbs_VERTEX); ex.More(); ex.Next())
    if (BRep_Tool::Pnt(TopoDS::Vertex(ex.Current())).Distance(BRep_Tool::Pnt(at)) < 1e-7) {
      at = TopoDS::Vertex(ex.Current());
      break;
    }
  return true;
}

}  // namespace

extern "C" {

int sk_sweep2(const SkShape* face, const double* plane, const int* kinds, const double* data, size_t n, double twist,
              double scale, int parallel, int round, SkShape** out) {
  return guard([&] {
    gp_Dir nd, xd;
    if (!plane_dirs(plane, nd, xd)) return fail("bad path plane");
    TopTools_ListOfShape edges;
    size_t off = 0;
    for (size_t i = 0; i < n; ++i) {
      TopoDS_Edge e;
      bool ok = false;
      if (!curve_edge(kinds[i], data, off, nd, xd, e, ok)) return fail("unknown curve kind");
      if (ok) edges.Append(e);
    }
    if (edges.IsEmpty()) return fail("the path is empty");
    BRepBuilderAPI_MakeWire mw;
    mw.Add(edges);
    if (!mw.IsDone()) return fail("the path isn't one connected chain");
    return sweep_spine(face->shape, mw.Wire(), TopoDS_Vertex(), twist, scale, parallel, round, out);
  });
}

// The curves as loose edges, one shape (encoded as in curve_edge).
int sk_curves_shape(const double* plane, const int* kinds, const double* data, size_t n, SkShape** out) {
  return guard([&] {
    gp_Dir nd, xd;
    if (!plane_dirs(plane, nd, xd)) return fail("bad plane");
    TopoDS_Compound all;
    BRep_Builder b;
    b.MakeCompound(all);
    size_t off = 0;
    for (size_t i = 0; i < n; ++i) {
      TopoDS_Edge e;
      bool ok = false;
      if (!curve_edge(kinds[i], data, off, nd, xd, e, ok)) return fail("unknown curve kind");
      if (ok) b.Add(all, e);
    }
    return put(out, all);
  });
}

// One edge of a shape as its own shape.
int sk_edge_shape(const SkShape* s, uint32_t edge, SkShape** out) {
  return guard([&] {
    TopoDS_Shape sub;
    if (!sub_shape(s->shape, 2, edge, sub)) return fail("no such edge");
    BRepBuilderAPI_Copy copy(sub);
    return put(out, copy.Shape());
  });
}

// Sweeps a face along the joined edges of `paths`; with `at`, the profile belongs at the path's point nearest it.
int sk_sweep_path(const SkShape* face, const SkShape* const* paths, size_t n, const double* at, double twist, double scale,
                  int parallel, int round, SkShape** out) {
  return guard([&] {
    TopoDS_Wire wire;
    if (!path_wire(paths, n, wire)) return fail("the path isn't one connected chain");
    TopoDS_Vertex v;
    if (at) {
      TopoDS_Wire cut;
      if (!vertex_on_path(wire, gp_Pnt(at[0], at[1], at[2]), cut, v)) return fail("the path has no such point");
      wire = cut;
    }
    return sweep_spine(face->shape, wire, v, twist, scale, parallel, round, out);
  });
}

}  // extern "C"

extern "C" {

// The natural axis of an edge or face: a straight edge's line, a circular edge's center axis, a cylinder's or
// cone's axis, a flat face's normal through its center. *found = 0 when it has none.
int sk_blend_of(const SkShape* s, uint32_t index, double* radius, int* convex, int* found) {
  return guard([&] {
    *found = 0;
    TopoDS_Shape sub;
    if (!sub_shape(s->shape, 1, index, sub)) return fail("no such face");
    TopoDS_Face f = TopoDS::Face(sub);
    double r = blend_radius(f);
    if (r <= 0.0) return 0;
    // Smooth on two sides (a hole's wall or a boss isn't).
    TopTools_IndexedDataMapOfShapeListOfShape edge_faces;
    TopExp::MapShapesAndAncestors(s->shape, TopAbs_EDGE, TopAbs_FACE, edge_faces);
    int smooth = 0;
    for (TopExp_Explorer ex(f, TopAbs_EDGE); ex.More(); ex.Next()) {
      TopoDS_Edge e = TopoDS::Edge(ex.Current());
      if (!edge_faces.Contains(e) || BRep_Tool::Degenerated(e)) continue;
      for (TopTools_ListIteratorOfListOfShape it(edge_faces.FindFromKey(e)); it.More(); it.Next()) {
        if (!it.Value().IsSame(f) && tangent_along(e, f, TopoDS::Face(it.Value()))) ++smooth;
      }
    }
    if (smooth < 2) return 0;
    // Convex when the face's outward normal points away from the curvature center.
    BRepGProp_Face gf(f);
    double u0, u1, v0, v1;
    gf.Bounds(u0, u1, v0, v1);
    gp_Pnt p;
    gp_Vec n;
    gf.Normal((u0 + u1) / 2, (v0 + v1) / 2, p, n);
    BRepAdaptor_Surface sf(f);
    gp_Pnt c;
    if (sf.GetType() == GeomAbs_Cylinder) {
      gp_Ax1 ax = sf.Cylinder().Axis();
      gp_Vec v(ax.Location(), p);
      c = ax.Location().Translated(gp_Vec(ax.Direction()) * v.Dot(gp_Vec(ax.Direction())));
    } else {
      gp_Torus t = sf.Torus();
      gp_Ax1 ax = t.Axis();
      gp_Vec v(ax.Location(), p);
      gp_Vec along = gp_Vec(ax.Direction()) * v.Dot(gp_Vec(ax.Direction()));
      gp_Vec radial = v - along;
      if (radial.Magnitude() < 1e-12) return 0;
      c = ax.Location().Translated(radial.Normalized() * t.MajorRadius());
    }
    *radius = r;
    *convex = n.Dot(gp_Vec(c, p)) > 0.0 ? 1 : 0;
    *found = 1;
    return 0;
  });
}

int sk_axis_of(const SkShape* s, int kind, uint32_t index, double* out, int* found) {
  return guard([&] {
    *found = 0;
    TopoDS_Shape sub;
    if (kind == 0 || !sub_shape(s->shape, kind, index, sub)) return fail("no such edge or face");
    gp_Ax1 ax;
    bool ok = false;
    if (kind == 2) {
      BRepAdaptor_Curve c(TopoDS::Edge(sub));
      if (c.GetType() == GeomAbs_Line) {
        gp_Pnt a = c.Value(c.FirstParameter()), b = c.Value(c.LastParameter());
        if (a.Distance(b) > 1e-9) {
          ax = gp_Ax1(a, gp_Dir(gp_Vec(a, b)));
          ok = true;
        }
      } else if (c.GetType() == GeomAbs_Circle) {
        ax = c.Circle().Axis();
        ok = true;
      } else {
        // A non-uniform scale leaves straight edges as B-splines: still a line if every sample lies on the chord.
        double u0 = c.FirstParameter(), u1 = c.LastParameter();
        gp_Pnt a = c.Value(u0), b = c.Value(u1);
        double len = a.Distance(b);
        if (len > 1e-9) {
          gp_Lin chord(a, gp_Dir(gp_Vec(a, b)));
          bool straight = true;
          for (int i = 1; i < 8 && straight; ++i) straight = chord.Distance(c.Value(u0 + (u1 - u0) * i / 8.0)) < 1e-7 * (1.0 + len);
          if (straight) {
            ax = gp_Ax1(a, chord.Direction());
            ok = true;
          }
        }
      }
    } else {
      BRepAdaptor_Surface f(TopoDS::Face(sub));
      if (f.GetType() == GeomAbs_Cylinder) {
        ax = f.Cylinder().Axis();
        ok = true;
      } else if (f.GetType() == GeomAbs_Cone) {
        ax = f.Cone().Axis();
        ok = true;
      } else if (f.GetType() == GeomAbs_Plane) {
        GProp_GProps props;
        BRepGProp::SurfaceProperties(sub, props);
        gp_Dir n = f.Plane().Axis().Direction();
        // A mirrored body's planes are left-handed: their axis points against the surface's normal.
        if (!f.Plane().Direct()) n.Reverse();
        if (TopoDS::Face(sub).Orientation() == TopAbs_REVERSED) n.Reverse();
        ax = gp_Ax1(props.CentreOfMass(), n);
        ok = true;
      }
    }
    if (!ok) return 0;
    out[0] = ax.Location().X(); out[1] = ax.Location().Y(); out[2] = ax.Location().Z();
    out[3] = ax.Direction().X(); out[4] = ax.Direction().Y(); out[5] = ax.Direction().Z();
    *found = 1;
    return 0;
  });
}

}  // extern "C"

extern "C" {

// The edges bounding a face, as indices in the shape's edge map (the ids picking and fillets use).
int sk_face_edges(const SkShape* s, uint32_t face, uint32_t** out, size_t* n) {
  return guard([&] {
    *out = nullptr;
    *n = 0;
    TopoDS_Face f;
    if (!face_at(s->shape, face, f)) return fail("no such face");
    TopTools_IndexedMapOfShape edges;
    TopExp::MapShapes(s->shape, TopAbs_EDGE, edges);
    std::vector<uint32_t> ids;
    for (TopExp_Explorer ex(f, TopAbs_EDGE); ex.More(); ex.Next()) {
      int i = edges.FindIndex(ex.Current());
      if (i > 0) {
        uint32_t id = uint32_t(i - 1);
        bool seen = false;
        for (uint32_t x : ids) seen = seen || x == id;
        if (!seen) ids.push_back(id);
      }
    }
    if (ids.empty()) return 0;
    auto arr = new uint32_t[ids.size()];
    for (size_t i = 0; i < ids.size(); ++i) arr[i] = ids[i];
    *out = arr;
    *n = ids.size();
    return 0;
  });
}

void sk_u32_array_free(uint32_t* arr) { delete[] arr; }

// The edges a fillet on `ids` runs along: the fillet builder takes in every edge joined to a picked one smoothly.
int sk_tangent_chain(const SkShape* s, const uint32_t* ids, size_t n, uint32_t** out, size_t* count) {
  return guard([&] {
    *out = nullptr;
    *count = 0;
    TopTools_IndexedMapOfShape edges;
    TopExp::MapShapes(s->shape, TopAbs_EDGE, edges);
    BRepFilletAPI_MakeFillet mk(s->shape);
    for (size_t i = 0; i < n; ++i) {
      if (ids[i] >= uint32_t(edges.Extent())) return fail("no such edge");
      mk.Add(1.0, TopoDS::Edge(edges(int(ids[i]) + 1)));
    }
    std::vector<uint32_t> all;
    for (int c = 1; c <= mk.NbContours(); ++c)
      for (int e = 1; e <= mk.NbEdges(c); ++e) {
        const int k = edges.FindIndex(mk.Edge(c, e));
        if (k > 0) all.push_back(uint32_t(k - 1));
      }
    std::sort(all.begin(), all.end());
    all.erase(std::unique(all.begin(), all.end()), all.end());
    if (all.empty()) return 0;
    auto arr = new uint32_t[all.size()];
    for (size_t i = 0; i < all.size(); ++i) arr[i] = all[i];
    *out = arr;
    *count = all.size();
    return 0;
  });
}

// A round tube of `radius` along one edge, its ends square to the edge.
int sk_edge_tube(const SkShape* s, uint32_t edge, double radius, SkShape** out) {
  return guard([&] {
    if (!(radius > 0.0)) return fail("tube radius must be positive");
    TopTools_IndexedMapOfShape edges;
    TopExp::MapShapes(s->shape, TopAbs_EDGE, edges);
    if (edge >= uint32_t(edges.Extent())) return fail("no such edge");
    const TopoDS_Edge e = TopoDS::Edge(edges(int(edge) + 1));
    if (BRep_Tool::Degenerated(e)) return fail("a degenerate edge");
    BRepAdaptor_Curve c(e);
    gp_Pnt p;
    gp_Vec d;
    c.D1(c.FirstParameter(), p, d);
    if (d.Magnitude() <= 1e-12) return fail("an edge without a direction");
    const TopoDS_Wire spine = BRepBuilderAPI_MakeWire(e).Wire();
    gp_Circ circ(gp_Ax2(p, gp_Dir(d)), radius);
    const TopoDS_Wire ring = BRepBuilderAPI_MakeWire(BRepBuilderAPI_MakeEdge(circ).Edge()).Wire();
    BRepBuilderAPI_MakeFace disk(ring, Standard_True);
    if (!disk.IsDone()) return fail("tube failed");
    BRepOffsetAPI_MakePipe pipe(spine, disk.Face());
    pipe.Build();
    if (!pipe.IsDone()) return fail("tube failed");
    TopoDS_Shape r = pipe.Shape();
    if (std::abs(volume_of(r)) <= 1e-12) return fail("tube failed");
    return put(out, r);
  });
}

}  // extern "C"

extern "C" {

// An edge's exact curve. kind 0 line (fixed: a, b), 1 full circle (center, normal, radius), 2 circular arc
// (a, mid, b), 3 anything else (*pts: npts sampled points, xyz each; free with sk_f64_array_free). With `plane` (a
// point and a normal; may be null), the curve's own points on that plane stand among the samples, one wherever two
// neighboring samples lie on either side.
int sk_edge_curve(const SkShape* s, uint32_t edge, const double* plane, int* kind, double* fixed, double** pts, size_t* npts) {
  return guard([&] {
    *pts = nullptr;
    *npts = 0;
    TopoDS_Shape sub;
    if (!sub_shape(s->shape, 2, edge, sub)) return fail("no such edge");
    BRepAdaptor_Curve c(TopoDS::Edge(sub));
    double t0 = c.FirstParameter(), t1 = c.LastParameter();
    auto put3 = [&](int at, const gp_XYZ& p) { fixed[at] = p.X(); fixed[at + 1] = p.Y(); fixed[at + 2] = p.Z(); };
    if (c.GetType() == GeomAbs_Line) {
      *kind = 0;
      put3(0, c.Value(t0).XYZ());
      put3(3, c.Value(t1).XYZ());
      return 0;
    }
    if (c.GetType() == GeomAbs_Circle) {
      gp_Circ circ = c.Circle();
      if (std::abs(t1 - t0 - 2.0 * std::acos(-1.0)) < 1e-9 || c.Value(t0).Distance(c.Value(t1)) < 1e-9) {
        *kind = 1;
        put3(0, circ.Location().XYZ());
        put3(3, circ.Axis().Direction().XYZ());
        fixed[6] = circ.Radius();
      } else {
        *kind = 2;
        put3(0, c.Value(t0).XYZ());
        put3(3, c.Value((t0 + t1) / 2.0).XYZ());
        put3(6, c.Value(t1).XYZ());
      }
      return 0;
    }
    *kind = 3;
    const int n = 48;
    auto at = [&](int i) { return t0 + (t1 - t0) * double(i) / n; };
    auto below = [&](double t) {
      gp_XYZ p = c.Value(t).XYZ();
      return (p.X() - plane[0]) * plane[3] + (p.Y() - plane[1]) * plane[4] + (p.Z() - plane[2]) * plane[5] < 0.0;
    };
    std::vector<double> found;
    auto add = [&](double t) {
      gp_Pnt p = c.Value(t);
      found.insert(found.end(), {p.X(), p.Y(), p.Z()});
    };
    bool side = false;  // of the sample before
    for (int i = 0; i <= n; ++i) {
      const bool now = plane && below(at(i));
      if (i > 0 && now != side) {
        // Halved until the two sides are neighboring numbers (60 halvings at most).
        double lo = at(i - 1), hi = at(i);
        for (int k = 0; k < 60; ++k) {
          const double mid = (lo + hi) / 2.0;
          if (mid == lo || mid == hi) break;
          (below(mid) == side ? lo : hi) = mid;
        }
        add(hi);
      }
      side = now;
      add(at(i));
    }
    auto arr = new double[found.size()];
    std::copy(found.begin(), found.end(), arr);
    *pts = arr;
    *npts = found.size() / 3;
    return 0;
  });
}

void sk_f64_array_free(double* arr) { delete[] arr; }

// Faces and loose curves cut where they meet, sharing the pieces: the network Fill works on. Faces keep their order
// first; a face cut in several or a curve lost in one is refused.
int sk_network(const SkShape* const* faces, size_t nf, const SkShape* const* curves, size_t nc, SkShape** out) {
  return guard([&] {
    TopTools_ListOfShape args;
    std::vector<TopoDS_Shape> given;
    for (size_t i = 0; i < nf; ++i) {
      TopExp_Explorer ex(faces[i]->shape, TopAbs_FACE);
      if (!ex.More()) return fail("a profile isn't a face");
      given.push_back(ex.Current());
      args.Append(ex.Current());
    }
    for (size_t i = 0; i < nc; ++i)
      for (TopExp_Explorer ex(curves[i]->shape, TopAbs_EDGE); ex.More(); ex.Next()) {
        if (BRep_Tool::Degenerated(TopoDS::Edge(ex.Current()))) continue;
        given.push_back(ex.Current());
        args.Append(ex.Current());
      }
    if (args.Extent() == 0) return fail("nothing to fill between");
    TopoDS_Compound all;
    BRep_Builder b;
    b.MakeCompound(all);
    if (args.Extent() == 1) {
      b.Add(all, args.First());
      return put(out, all);
    }
    BRepAlgoAPI_BuilderAlgo gf;
    gf.SetArguments(args);
    gf.SetFuzzyValue(1e-4);
    gf.SetNonDestructive(Standard_True);
    gf.Build();
    if (!gf.IsDone() || gf.HasErrors()) return fail("the profiles and curves couldn't be joined");
    TopTools_IndexedMapOfShape added;
    for (const auto& g : given) {
      const TopTools_ListOfShape& images = gf.Modified(g);
      if (images.IsEmpty()) {
        if (!gf.IsDeleted(g) && !added.Contains(g)) {
          added.Add(g);
          b.Add(all, g);
        }
        continue;
      }
      for (TopTools_ListIteratorOfListOfShape it(images); it.More(); it.Next())
        if (!added.Contains(it.Value())) {
          added.Add(it.Value());
          b.Add(all, it.Value().Oriented(TopAbs_FORWARD));
        }
    }
    return put(out, all);
  });
}

// Faces sewn into a solid.
int sk_sew_solid(const SkShape* const* faces, size_t n, double tol, SkShape** out) {
  return guard([&] {
    BRepBuilderAPI_Sewing sew(tol);
    for (size_t i = 0; i < n; ++i)
      for (TopExp_Explorer ex(faces[i]->shape, TopAbs_FACE); ex.More(); ex.Next()) sew.Add(ex.Current());
    sew.Perform();
    TopoDS_Shape sewn = sew.SewedShape();
    if (sewn.IsNull()) return fail("the faces couldn't be joined");
    for (TopExp_Explorer ex(sewn, TopAbs_SHELL); ex.More(); ex.Next()) {
      TopoDS_Shell shell = TopoDS::Shell(ex.Current());
      if (!BRep_Tool::IsClosed(shell)) continue;
      BRepBuilderAPI_MakeSolid mk(shell);
      if (!mk.IsDone()) continue;
      ShapeFix_Solid fix;
      fix.Init(mk.Solid());
      fix.Perform();
      TopoDS_Shape solid = fix.Solid();
      if (solid.IsNull()) continue;
      GProp_GProps props;
      BRepGProp::VolumeProperties(solid, props);
      if (props.Mass() < 0.0) solid.Reverse();
      return put(out, solid);
    }
    return fail("the faces don't close up into a solid");
  });
}

// Fill: a smooth surface through a closed loop of the shape's edges (C0 to them), sewn onto the shape; a shell
// that closes up becomes a solid (a hole in a mesh or a missing face filled).
int sk_fill(const SkShape* s, const uint32_t* ids, size_t n, SkShape** out) {
  return guard([&] {
    if (n == 0) return fail("pick the edges around the opening");
    TopTools_IndexedMapOfShape edges;
    TopExp::MapShapes(s->shape, TopAbs_EDGE, edges);
    BRepOffsetAPI_MakeFilling fill;
    for (size_t i = 0; i < n; ++i) {
      if (ids[i] >= uint32_t(edges.Extent())) return fail("no such edge");
      fill.Add(TopoDS::Edge(edges(int(ids[i]) + 1)), GeomAbs_C0, Standard_True);
    }
    fill.Build();
    if (!fill.IsDone()) return fail("those edges don't close a loop to fill");
    TopoDS_Shape patch = fill.Shape();
    BRepBuilderAPI_Sewing sew(1e-3);
    sew.Add(s->shape);
    sew.Add(patch);
    sew.Perform();
    TopoDS_Shape sewn = sew.SewedShape();
    if (sewn.IsNull()) return fail("the filled face couldn't be joined to the body");
    // A shell that now closes becomes a solid.
    for (TopExp_Explorer ex(sewn, TopAbs_SHELL); ex.More(); ex.Next()) {
      TopoDS_Shell shell = TopoDS::Shell(ex.Current());
      if (!BRep_Tool::IsClosed(shell)) continue;
      BRepBuilderAPI_MakeSolid mk(shell);
      if (!mk.IsDone()) continue;
      ShapeFix_Solid fix;
      fix.Init(mk.Solid());
      fix.Perform();
      TopoDS_Shape solid = fix.Solid();
      if (!solid.IsNull() && BRepCheck_Analyzer(solid).IsValid()) return put(out, solid);
    }
    return put(out, sewn);
  });
}

}  // extern "C"

extern "C" {

// The face with its closed boundary wires only: loose sketch lines left inside a region (inner or open edges) are dropped.
// LocOpe_DPrism leans every edge it is given and fails on such an edge (#103).
static TopoDS_Face boundary_only(const TopoDS_Face& f) {
  bool loose = false;
  for (TopoDS_Iterator it(f, Standard_False); it.More(); it.Next()) {
    if (it.Value().ShapeType() != TopAbs_WIRE) continue;
    if (!BRep_Tool::IsClosed(it.Value())) loose = true;
    for (TopoDS_Iterator e(it.Value(), Standard_False); e.More(); e.Next()) {
      TopAbs_Orientation o = e.Value().Orientation();
      if (o == TopAbs_INTERNAL || o == TopAbs_EXTERNAL) loose = true;
    }
  }
  if (!loose) return f;
  BRep_Builder b;
  TopoDS_Face g = TopoDS::Face(f.EmptyCopied());
  for (TopoDS_Iterator it(f, Standard_False); it.More(); it.Next()) {
    if (it.Value().ShapeType() != TopAbs_WIRE) continue;
    TopoDS_Wire kept;
    b.MakeWire(kept);
    int n = 0;
    for (TopoDS_Iterator e(it.Value(), Standard_False); e.More(); e.Next()) {
      TopAbs_Orientation o = e.Value().Orientation();
      if (o == TopAbs_INTERNAL || o == TopAbs_EXTERNAL) continue;
      b.Add(kept, e.Value());
      n++;
    }
    if (n == 0 || !BRep_Tool::IsClosed(kept)) continue;
    kept.Closed(Standard_True);
    kept.Orientation(it.Value().Orientation());
    b.Add(g, kept);
  }
  return g;
}

// Extrudes a planar face along (dx, dy, dz) (which must be along its normal, either way), with the side walls
// leaning in by `angle` radians (out for a negative angle).
int sk_prism_draft(const SkShape* face, double dx, double dy, double dz, double angle, SkShape** out) {
  return guard([&] {
    TopExp_Explorer ex(face->shape, TopAbs_FACE);
    if (!ex.More()) return fail("not a face");
    TopoDS_Face f = boundary_only(TopoDS::Face(ex.Current()));
    gp_Vec dir(dx, dy, dz);
    double height = dir.Magnitude();
    if (height <= 0.0) return fail("extrude distance is zero");
    gp_Pnt o;
    gp_Dir n;
    if (!plane_of(f, o, n)) return fail("only flat faces can be extruded");
    // LocOpe measures the height along the leaning wall; scale it so the cap lands at `height`.
    if (std::abs(gp_Vec(n).Dot(dir)) < height * (1.0 - 1e-6)) return fail("a drafted extrude goes straight out of the face");
    // Walls leaning out: LocOpe rounds the corners where they part, so a one-loop profile goes as a ruled loft to its
    // outline grown with sharp corners instead (corners stay sharp, as with walls leaning in).
    if (angle < 0.0) {
      int loops = 0;
      for (TopExp_Explorer w(f, TopAbs_WIRE); w.More(); w.Next()) ++loops;
      TopoDS_Wire outer = BRepTools::OuterWire(f);
      if (loops == 1 && !outer.IsNull()) {
        double grow = height * std::tan(-angle);
        auto area = [](const TopoDS_Wire& w) {
          BRepBuilderAPI_MakeFace mf(w, Standard_True);
          if (!mf.IsDone()) return -1.0;
          GProp_GProps g;
          BRepGProp::SurfaceProperties(mf.Face(), g);
          return std::abs(g.Mass());
        };
        double before = area(outer);
        for (double d : {grow, -grow}) {
          BRepOffsetAPI_MakeOffset mk(f, GeomAbs_Intersection);
          mk.Perform(d);
          if (!mk.IsDone() || mk.Shape().IsNull()) continue;
          TopExp_Explorer we(mk.Shape(), TopAbs_WIRE);
          if (!we.More()) continue;
          TopoDS_Wire top = TopoDS::Wire(we.Current());
          if (area(top) <= before) continue;
          gp_Trsf t;
          t.SetTranslation(dir);
          TopoDS_Wire moved = TopoDS::Wire(BRepBuilderAPI_Transform(top, t, Standard_True).Shape());
          BRepOffsetAPI_ThruSections loft(Standard_True, Standard_True);
          loft.AddWire(outer);
          loft.AddWire(moved);
          loft.Build();
          if (!loft.IsDone()) break;
          TopoDS_Shape r = loft.Shape();
          if (!r.IsNull() && BRepCheck_Analyzer(r).IsValid() && volume_of(r) > 0.0) return put(out, r);
          break;
        }
      }
    }
    LocOpe_DPrism dp(f, height / std::cos(angle), angle);
    TopoDS_Shape r = dp.Shape();
    if (r.IsNull()) return fail("draft extrude failed");
    // It grows along the face's own normal; mirror it through the face when that's the wrong way.
    double along = 0.0;
    {
      Bnd_Box b;
      BRepBndLib::Add(r, b);
      double x0, y0, z0, x1, y1, z1;
      b.Get(x0, y0, z0, x1, y1, z1);
      gp_Vec c(o, gp_Pnt((x0 + x1) / 2.0, (y0 + y1) / 2.0, (z0 + z1) / 2.0));
      along = c.Dot(dir);
    }
    if (along < 0.0) {
      gp_Trsf m;
      m.SetMirror(gp_Ax2(o, n));
      r = BRepBuilderAPI_Transform(r, m, Standard_True).Shape();
    }
    BRepCheck_Analyzer check(r);
    if (!check.IsValid()) {
      ShapeFix_Solid fix;
      TopExp_Explorer sh(r, TopAbs_SHELL);
      if (!sh.More()) return fail("draft extrude made no solid");
      fix.Init(BRepBuilderAPI_MakeSolid(TopoDS::Shell(sh.Current())).Solid());
      fix.Perform();
      r = fix.Solid();
      if (r.IsNull() || !BRepCheck_Analyzer(r).IsValid()) return fail("draft angle too steep for this height");
    }
    if (volume_of(r) < 0.0) return fail("draft extrude came out inside out");
    return put(out, r);
  });
}

}  // extern "C"

extern "C" {

int sk_edge_count(const SkShape* s, uint32_t* n) {
  return guard([&] {
    TopTools_IndexedMapOfShape map;
    TopExp::MapShapes(s->shape, TopAbs_EDGE, map);
    *n = uint32_t(map.Extent());
    return 0;
  });
}

namespace {
int offset_result(BRepOffsetAPI_MakeOffset& mk, double distance, SkShape** out) {
  mk.Perform(distance);
  if (!mk.IsDone()) return fail("offset failed (too far for this shape?)");
  TopoDS_Shape r = mk.Shape();
  if (r.IsNull()) return fail("offset made nothing");
  return put(out, r);
}
}  // namespace

// A 2D offset of a connected chain of planar curves (encoded as in curve_edge), corners joined sharp. Open
// chains stay open. Returns the offset edges as one shape.
int sk_offset_curves(const double* plane, const int* kinds, const double* data, size_t n, double distance, SkShape** out) {
  return guard([&] {
    gp_Dir nd, xd;
    if (!plane_dirs(plane, nd, xd)) return fail("bad sketch plane");
    TopTools_ListOfShape edges;
    size_t off = 0;
    for (size_t i = 0; i < n; ++i) {
      TopoDS_Edge e;
      bool ok = false;
      if (!curve_edge(kinds[i], data, off, nd, xd, e, ok)) return fail("unknown curve kind");
      if (ok) edges.Append(e);
    }
    if (edges.IsEmpty()) return fail("nothing to offset");
    BRepBuilderAPI_MakeWire mw;
    mw.Add(edges);
    if (!mw.IsDone()) return fail("the curves aren't one connected chain");
    TopoDS_Wire w = mw.Wire();
    gp_Pln pln(gp_Ax3(gp_Pnt(plane[0], plane[1], plane[2]), nd, xd));
    // A closed chain: offset as the face it bounds, so a positive distance always goes outwards and a negative one
    // inwards. A bare closed wire's offset side follows the order its curves were drawn in (#125: a filleted
    // rectangle went outwards for both signs, a plain one inwards for both).
    if (BRep_Tool::IsClosed(w)) {
      BRepBuilderAPI_MakeFace bounded(pln, w, Standard_True);
      if (bounded.IsDone()) {
        ShapeFix_Face fix(bounded.Face());
        fix.FixOrientationMode() = 1;
        fix.Perform();
        BRepOffsetAPI_MakeOffset mk(fix.Face(), GeomAbs_Intersection);
        return offset_result(mk, distance, out);
      }
    }
    // An open chain always goes to its left, whatever the distance's sign. Seen from behind the plane its right is its
    // left, so a negative distance goes there.
    if (distance < 0) pln = gp_Pln(gp_Ax3(pln.Location(), nd.Reversed(), xd));
    BRepBuilderAPI_MakeFace base(pln);
    if (!base.IsDone()) return fail("bad sketch plane");
    BRepOffsetAPI_MakeOffset mk;
    mk.Init(base.Face(), GeomAbs_Intersection, !BRep_Tool::IsClosed(w));
    mk.AddWire(w);
    return offset_result(mk, std::abs(distance), out);
  });
}

// A 2D offset of all of a planar face's boundaries (outwards when positive), corners joined sharp.
int sk_offset_face_outline(const SkShape* face, double distance, SkShape** out) {
  return guard([&] {
    TopExp_Explorer ex(face->shape, TopAbs_FACE);
    if (!ex.More()) return fail("not a face");
    BRepOffsetAPI_MakeOffset mk(TopoDS::Face(ex.Current()), GeomAbs_Intersection);
    return offset_result(mk, distance, out);
  });
}

}  // extern "C"

struct SkLines {
  std::vector<double> xy;        // all points, x y pairs
  std::vector<uint32_t> lens;    // points per polyline
  std::vector<uint8_t> hidden;   // 1 when the polyline is behind something
};

extern "C" {

// Hidden-line projection of shapes onto a view plane: frame = origin, direction toward the viewer, x axis
// (9 doubles). Polylines are in view-plane millimeters.
int sk_hlr(const SkShape* const* shapes, size_t n, const double* frame, double deflection, SkLines** out) {
  return guard([&] {
    *out = nullptr;
    gp_Vec d(frame[3], frame[4], frame[5]), x(frame[6], frame[7], frame[8]);
    if (d.Magnitude() <= 0.0 || x.Magnitude() <= 0.0 || d.IsParallel(x, 1e-9)) return fail("bad view direction");
    Handle(HLRBRep_Algo) algo = new HLRBRep_Algo();
    for (size_t i = 0; i < n; ++i) algo->Add(shapes[i]->shape);
    HLRAlgo_Projector proj(gp_Ax2(gp_Pnt(frame[0], frame[1], frame[2]), gp_Dir(d), gp_Dir(x)));
    algo->Projector(proj);
    algo->Update();
    algo->Hide();
    HLRBRep_HLRToShape h(algo);
    auto lines = new SkLines();
    auto add = [&](const TopoDS_Shape& comp, uint8_t hidden) {
      if (comp.IsNull()) return;
      for (TopExp_Explorer ex(comp, TopAbs_EDGE); ex.More(); ex.Next()) {
        BRepAdaptor_Curve c(TopoDS::Edge(ex.Current()));
        GCPnts_TangentialDeflection pts(c, 0.1, deflection);
        int m = pts.NbPoints();
        if (m < 2) continue;
        for (int k = 1; k <= m; ++k) {
          gp_Pnt p = pts.Value(k);
          lines->xy.push_back(p.X());
          lines->xy.push_back(p.Y());
        }
        lines->lens.push_back(uint32_t(m));
        lines->hidden.push_back(hidden);
      }
    };
    add(h.VCompound(), 0);
    add(h.OutLineVCompound(), 0);
    add(h.HCompound(), 1);
    add(h.OutLineHCompound(), 1);
    *out = lines;
    return 0;
  });
}

void sk_lines_free(SkLines* l) { delete l; }
size_t sk_lines_count(const SkLines* l) { return l->lens.size(); }
const uint32_t* sk_lines_lens(const SkLines* l) { return l->lens.data(); }
const uint8_t* sk_lines_hidden(const SkLines* l) { return l->hidden.data(); }
size_t sk_lines_points(const SkLines* l) { return l->xy.size() / 2; }
const double* sk_lines_xy(const SkLines* l) { return l->xy.data(); }

}  // extern "C"

// ---------------------------------------------------------------- Wrap & Emboss
#include <Geom_CylindricalSurface.hxx>
#include <Geom_ConicalSurface.hxx>
#include <Geom2dAPI_Interpolate.hxx>
#include <Geom2d_BSplineCurve.hxx>
#include <Geom2d_TrimmedCurve.hxx>
#include <GCE2d_MakeSegment.hxx>
#include <TColgp_HArray1OfPnt2d.hxx>
#include <BRepTools_WireExplorer.hxx>
#include <ShapeFix_Face.hxx>
#include <BRepBuilderAPI_MakeVertex.hxx>
#include <gp_Cylinder.hxx>
#include <gp_Cone.hxx>

namespace {

// How a sketch plane's points land on a round face: kept lengths (arc length round the axis, length along it),
// so the profile isn't stretched (the manual's "maintains the surface-area dimensions").
struct Wrapper {
  bool cone = false;
  double radius = 0, angle = 0;  // cylinder radius; cone half-angle (the cone is ours: apex at the origin)
  gp_Pnt center;                 // the profile's centre, on the sketch plane
  gp_Vec along, across;          // in the plane: round the axis, and towards the axis direction
  double rot_c = 1, rot_s = 0;   // the profile's rotation about its centre
  double u0 = 0, v0 = 0;         // where the centre lands (surface parameters)
  double v_shift = 0;            // the skin cone's slant parameter against the face's (it sits a little apart)
  Handle(Geom_Surface) surface;

  gp_Pnt2d uv(const gp_Pnt& w) const {
    gp_Vec d(center, w);
    double s0 = d.Dot(along), t0 = d.Dot(across);
    double s = s0 * rot_c - t0 * rot_s, t = s0 * rot_s + t0 * rot_c;
    if (!cone) return gp_Pnt2d(u0 + s / radius, v0 + t);
    // A cone unrolls flat into a sector: the centre sits at slant distance v0 from the apex, angle 0.
    double x = v0 + t, y = s;
    double rho = std::sqrt(x * x + y * y);
    return gp_Pnt2d(u0 + std::atan2(y, x) / std::sin(angle), rho + v_shift);
  }
};

// The face's points as the wrapper maps them, sampled along each edge in wire order.
bool wrap_wire(const TopoDS_Wire& wire, const TopoDS_Face& on, const Wrapper& w, TopoDS_Wire& out) {
  BRepBuilderAPI_MakeWire mw;
  for (BRepTools_WireExplorer ex(wire, on); ex.More(); ex.Next()) {
    const TopoDS_Edge& e = ex.Current();
    BRepAdaptor_Curve c(e);
    double a = c.FirstParameter(), b = c.LastParameter();
    if (e.Orientation() == TopAbs_REVERSED) std::swap(a, b);
    Handle(Geom2d_Curve) c2;
    if (!w.cone && c.GetType() == GeomAbs_Line) {
      gp_Pnt2d p = w.uv(c.Value(a)), q = w.uv(c.Value(b));
      if (p.Distance(q) < 1e-9) continue;
      c2 = GCE2d_MakeSegment(p, q).Value();
    } else {
      GProp_GProps g;
      BRepGProp::LinearProperties(e, g);
      int n = std::max(16, std::min(400, int(g.Mass() / 0.25) + 8));
      Handle(TColgp_HArray1OfPnt2d) pts = new TColgp_HArray1OfPnt2d(1, n);
      for (int i = 0; i < n; ++i) pts->SetValue(i + 1, w.uv(c.Value(a + (b - a) * i / (n - 1))));
      bool closed = pts->Value(1).Distance(pts->Value(n)) < 1e-9;
      if (closed) {
        // A whole circle: interpolate it as a periodic curve through all but the repeated end.
        Handle(TColgp_HArray1OfPnt2d) open = new TColgp_HArray1OfPnt2d(1, n - 1);
        for (int i = 1; i < n; ++i) open->SetValue(i, pts->Value(i));
        Geom2dAPI_Interpolate ip(open, Standard_True, 1e-9);
        ip.Perform();
        if (!ip.IsDone()) return false;
        c2 = ip.Curve();
      } else {
        Geom2dAPI_Interpolate ip(pts, Standard_False, 1e-9);
        ip.Perform();
        if (!ip.IsDone()) return false;
        c2 = ip.Curve();
      }
    }
    BRepBuilderAPI_MakeEdge me(c2, w.surface, c2->FirstParameter(), c2->LastParameter());
    if (!me.IsDone()) return false;
    mw.Add(me.Edge());
    if (!mw.IsDone()) return false;
  }
  if (!mw.IsDone()) return false;
  out = mw.Wire();
  BRepLib::BuildCurves3d(out);
  return true;
}

}  // namespace

extern "C" {

// Wraps flat sketch regions onto a body's cylindrical or conical face (lengths kept) and raises them by `depth`
// (negative engraves). `face` < 0 picks the round face nearest the profiles. `frame` = plane origin, x, y.
// `rotation` turns the profiles about their centre (radians); `center` (3 numbers, or null) is the point on the
// face the profiles' centre goes to (default: the face round from the profile, facing the sketch).
int sk_wrap_emboss(const SkShape* body, int64_t face, const SkShape* const* regions, size_t n, const double* frame, double depth,
                   double rotation, const double* center, SkShape** out) {
  return guard([&] {
    if (n == 0) return fail("pick sketch profiles to wrap");
    if (!(std::abs(depth) > 1e-7)) return fail("the emboss depth must not be zero");
    gp_Vec x(frame[3], frame[4], frame[5]), y(frame[6], frame[7], frame[8]);
    gp_Vec nrm = x.Crossed(y);
    if (nrm.Magnitude() < 1e-12) return fail("bad sketch plane");
    nrm.Normalize();
    Bnd_Box box;
    for (size_t i = 0; i < n; ++i) BRepBndLib::Add(regions[i]->shape, box);
    if (box.IsVoid()) return fail("empty profiles");
    double x0, y0, z0, x1, y1, z1;
    box.Get(x0, y0, z0, x1, y1, z1);
    gp_Pnt pc((x0 + x1) / 2, (y0 + y1) / 2, (z0 + z1) / 2);

    TopoDS_Face target;
    if (face >= 0) {
      if (!face_at(body->shape, uint32_t(face), target)) return fail("no such face");
    } else {
      // The round face nearest the profiles' centre.
      double best = 1e300;
      TopoDS_Vertex v = BRepBuilderAPI_MakeVertex(pc);
      for (TopExp_Explorer ex(body->shape, TopAbs_FACE); ex.More(); ex.Next()) {
        TopoDS_Face f = TopoDS::Face(ex.Current());
        GeomAbs_SurfaceType t = BRepAdaptor_Surface(f).GetType();
        if (t != GeomAbs_Cylinder && t != GeomAbs_Cone) continue;
        BRepExtrema_DistShapeShape d(v, f);
        if (d.IsDone() && d.Value() < best) {
          best = d.Value();
          target = f;
        }
      }
      if (target.IsNull()) return fail("the body has no cylindrical or conical face");
    }
    BRepAdaptor_Surface sa(target);
    Wrapper w;
    gp_Pnt loc;
    gp_Dir zd;
    if (sa.GetType() == GeomAbs_Cylinder) {
      gp_Cylinder c = sa.Cylinder();
      loc = c.Location();
      zd = c.Axis().Direction();
      w.radius = c.Radius();
    } else if (sa.GetType() == GeomAbs_Cone) {
      gp_Cone k = sa.Cone();
      w.cone = true;
      w.angle = std::abs(k.SemiAngle());
      loc = k.Apex();
      // Our cone grows along +z from its apex.
      zd = k.SemiAngle() > 0 ? k.Axis().Direction() : k.Axis().Direction().Reversed();
    } else {
      return fail("Wrap & Emboss needs a cylindrical or conical face");
    }
    gp_Vec z(zd);
    gp_Vec side = nrm - z * nrm.Dot(z);
    if (side.Magnitude() < 1e-6) return fail("the sketch faces along the axis: draw it on a plane beside the face");
    gp_Dir d0(side);
    gp_Dir t = zd.Crossed(d0);
    w.along = gp_Vec(t);
    gp_Vec across = nrm.Crossed(w.along);
    if (across.Dot(z) < 0) across.Reverse();
    w.across = across.Normalized();
    w.center = pc;
    w.rot_c = std::cos(rotation);
    w.rot_s = std::sin(rotation);
    // The skin starts a little under the face (above it for an engraving), so the boolean meets a real overlap
    // rather than two surfaces lying on each other; the profile is still measured on the face itself.
    double sink = std::max(1e-3, std::min(0.25 * std::abs(depth), 0.05 * (w.cone ? 1.0 : w.radius)));
    double sgn = depth > 0 ? 1.0 : -1.0;
    double thick = sgn * (std::abs(depth) + sink);
    double skin_r = w.radius - sgn * sink;
    if (!w.cone && !(skin_r > 1e-6)) return fail("the face is too small for that engraving");
    gp_Pnt skin_apex = loc.Translated(gp_Vec(zd) * (sgn * sink / std::sin(w.cone ? w.angle : 1.0)));
    gp_Vec dc(loc, center ? gp_Pnt(center[0], center[1], center[2]) : pc);
    if (!w.cone) {
      w.surface = new Geom_CylindricalSurface(gp_Ax3(loc, zd, d0), skin_r);
      // A given centre is a point on the face (its angle round the axis); else the profile's own offset across
      // the axis, as arc length, from the side facing the sketch.
      w.u0 = center ? std::atan2(dc.Dot(gp_Vec(t)), dc.Dot(gp_Vec(d0))) : dc.Dot(gp_Vec(t)) / w.radius;
      w.v0 = dc.Dot(z);
    } else {
      w.surface = new Geom_ConicalSurface(gp_Ax3(skin_apex, zd, d0), w.angle, 0.0);
      w.v_shift = -sgn * sink * std::cos(w.angle) / std::sin(w.angle);
      double rho = dc.Dot(z) / std::cos(w.angle);
      if (!(rho > 1e-6)) return fail("the profile sits beyond the cone's tip");
      w.v0 = rho;
      double r = rho * std::sin(w.angle);
      w.u0 = center ? std::atan2(dc.Dot(gp_Vec(t)), dc.Dot(gp_Vec(d0))) : dc.Dot(gp_Vec(t)) / r;
    }

    TopoDS_Shape result = body->shape;
    for (size_t i = 0; i < n; ++i) {
      for (TopExp_Explorer ex(regions[i]->shape, TopAbs_FACE); ex.More(); ex.Next()) {
        TopoDS_Face flat = TopoDS::Face(ex.Current());
        TopoDS_Wire outer = BRepTools::OuterWire(flat);
        TopoDS_Wire wrapped;
        if (outer.IsNull() || !wrap_wire(outer, flat, w, wrapped)) return fail("couldn't wrap that profile");
        BRepBuilderAPI_MakeFace mf(w.surface, wrapped, Standard_True);
        if (!mf.IsDone()) return fail("couldn't wrap that profile onto the face");
        for (TopExp_Explorer wx(flat, TopAbs_WIRE); wx.More(); wx.Next()) {
          TopoDS_Wire hole = TopoDS::Wire(wx.Current());
          if (hole.IsSame(outer)) continue;
          TopoDS_Wire wh;
          if (!wrap_wire(hole, flat, w, wh)) return fail("couldn't wrap a hole of that profile");
          mf.Add(wh);
        }
        ShapeFix_Face fix(mf.Face());
        fix.Perform();
        TopoDS_Face skin = fix.Face();
        BRepLib::BuildCurves3d(skin);
        auto thicken = [&](double d) {
          BRepOffsetAPI_MakeThickSolid mk;
          mk.MakeThickSolidBySimple(skin, d);
          mk.Build();
          if (!mk.IsDone()) return TopoDS_Shape();
          // The offset of a lone face can come out inside out.
          TopoDS_Shape r = mk.Shape();
          if (volume_of(r) < 0) r.Reverse();
          return r;
        };
        TopoDS_Shape solid = thicken(thick);
        if (solid.IsNull()) return fail("couldn't raise the wrapped profile");
        // Raised material sits outside the face, an engraving inside: flip if the face came out turned over. Which
        // side it went is read from its corners' distance off the skin (the centre of mass of a profile reaching
        // most of the way round lies inside the face whichever side the material is on).
        double furthest = 0;
        for (TopExp_Explorer vx(solid, TopAbs_VERTEX); vx.More(); vx.Next()) {
          gp_Vec rel(w.cone ? skin_apex : loc, BRep_Tool::Pnt(TopoDS::Vertex(vx.Current())));
          double a = rel.Dot(z), r = (rel - z * a).Magnitude();
          double off = w.cone ? r * std::cos(w.angle) - a * std::sin(w.angle) : r - skin_r;
          if (std::abs(off) > std::abs(furthest)) furthest = off;
        }
        if ((depth > 0) != (furthest > 0)) {
          solid = thicken(-thick);
          if (solid.IsNull()) return fail("couldn't raise the wrapped profile");
        }
        if (depth > 0) {
          BRepAlgoAPI_Fuse op(result, solid);
          if (!op.IsDone() || op.HasErrors()) return fail("the emboss couldn't join the body");
          result = merged_result(op);
        } else {
          BRepAlgoAPI_Cut op(result, solid);
          if (!op.IsDone() || op.HasErrors()) return fail("the engraving couldn't cut the body");
          result = merged_result(op);
        }
      }
    }
    BRepCheck_Analyzer check(result);
    if (!check.IsValid()) return fail("Wrap & Emboss made an invalid body");
    return put(out, result);
  });
}

}  // extern "C"

// ---------------------------------------------------------------- Fillet sizes and corners
#include <BRepPrimAPI_MakeSphere.hxx>
#include <BRepLProp_SLProps.hxx>
#include <TopTools_IndexedDataMapOfShapeListOfShape.hxx>
#include <TopTools_ListOfShape.hxx>
#include <TopTools_MapOfShape.hxx>

namespace {

// Outward normal of `f` at the point of it nearest `p`.
bool normal_near(const TopoDS_Face& f, const gp_Pnt& p, gp_Dir& n) {
  Handle(Geom_Surface) g = BRep_Tool::Surface(f);
  if (g.IsNull()) return false;
  ShapeAnalysis_Surface sas(g);
  gp_Pnt2d uv = sas.ValueOfUV(p, 1e-7);
  BRepLProp_SLProps props(BRepAdaptor_Surface(f), uv.X(), uv.Y(), 1, 1e-9);
  if (!props.IsNormalDefined()) return false;
  n = props.Normal();
  if (f.Orientation() == TopAbs_REVERSED) n.Reverse();
  return true;
}

// The radius that gives a fillet of chord `width` along `e`: the chord of a circle meeting two faces whose normals
// are θ apart is 2 r sin(θ / 2). Measured at points along the edge (relative parameter 0..1, ends inset a little):
// `law` gets (t, r) at each, `r` their mean. Where θ changes along the edge the law keeps the chord constant.
bool chordal_radius(const TopoDS_Shape& s, const TopoDS_Edge& e, double width, double& r, std::vector<std::pair<double, double>>& law) {
  TopTools_IndexedDataMapOfShapeListOfShape ef;
  TopExp::MapShapesAndAncestors(s, TopAbs_EDGE, TopAbs_FACE, ef);
  int k = ef.FindIndex(e);
  if (k == 0 || ef(k).Extent() != 2) return false;
  TopoDS_Face fa = TopoDS::Face(ef(k).First()), fb = TopoDS::Face(ef(k).Last());
  BRepAdaptor_Curve c(e);
  double sum = 0;
  law.clear();
  const int steps = 12;
  for (int i = 0; i <= steps; ++i) {
    double t = std::min(std::max(double(i) / steps, 1e-3), 1.0 - 1e-3);
    gp_Pnt p = c.Value(c.FirstParameter() + (c.LastParameter() - c.FirstParameter()) * t);
    gp_Dir na, nb;
    if (!normal_near(fa, p, na) || !normal_near(fb, p, nb)) continue;
    double theta = na.Angle(nb);
    if (theta < 1e-3) continue;
    double ri = width / (2.0 * std::sin(theta / 2.0));
    sum += ri;
    law.push_back({double(i) / steps, ri});
  }
  if (law.empty()) return false;
  r = sum / double(law.size());
  return true;
}

}  // namespace

extern "C" {

// Fillets `ids` with `size` as the radius, or as the chord width (`chordal`). `setback` > 0 gives Setback corners:
// where three or more of the rounded edges meet, the corner is cut back to `setback` from the vertex and closed
// with one smooth patch, tangent to the faces around it, instead of the rolling ball.
int sk_fillet_edges_ex(const SkShape* s, const uint32_t* ids, size_t n, double size, int chordal, double setback, SkShape** out) {
  return guard([&] {
    TopTools_IndexedMapOfShape edges;
    TopExp::MapShapes(s->shape, TopAbs_EDGE, edges);
    BRepFilletAPI_MakeFillet mk(s->shape);
    std::vector<TopoDS_Edge> picked;
    double largest = 0;
    for (size_t i = 0; i < n; ++i) {
      if (ids[i] >= uint32_t(edges.Extent())) return fail("no such edge");
      TopoDS_Edge e = TopoDS::Edge(edges(int(ids[i]) + 1));
      double r = size;
      std::vector<std::pair<double, double>> law;
      if (chordal && !chordal_radius(s->shape, e, size, r, law)) return fail("a chordal fillet needs an edge between two faces");
      double lo = r, hi = r;
      for (const auto& [t, ri] : law) {
        lo = std::min(lo, ri);
        hi = std::max(hi, ri);
      }
      // The angle between the faces changes along the edge: the radius follows it, so the chord stays the same.
      if (chordal && law.size() >= 2 && law.front().first == 0.0 && law.back().first == 1.0 && hi - lo > 1e-6 * hi) {
        TColgp_Array1OfPnt2d uandr(1, int(law.size()));
        for (size_t j = 0; j < law.size(); ++j) uandr.SetValue(int(j) + 1, gp_Pnt2d(law[j].first, law[j].second));
        mk.Add(uandr, e);
      } else {
        mk.Add(r, e);
      }
      picked.push_back(e);
      largest = std::max(largest, hi);
    }
    mk.Build();
    if (!mk.IsDone()) return fail("fillet failed (radius too large?)");
    TopoDS_Shape rolled = mk.Shape();
    if (!(setback > 0)) return put_checked(out, rolled, s->shape, "fillet failed (radius too large?)", true);

    // Corners: vertices where three or more picked edges meet.
    TopTools_IndexedDataMapOfShapeListOfShape ve;
    TopExp::MapShapesAndAncestors(s->shape, TopAbs_VERTEX, TopAbs_EDGE, ve);
    std::vector<std::pair<gp_Pnt, double>> corners;  // the vertex, and its shortest rounded edge
    for (int i = 1; i <= ve.Extent(); ++i) {
      // Distinct picked edges at the vertex (the ancestor list may hold an edge once per face it bounds).
      int count = 0;
      double shortest = 1e300;
      for (const TopoDS_Edge& e : picked) {
        bool here = false;
        for (TopTools_ListIteratorOfListOfShape it(ve(i)); it.More() && !here; it.Next()) here = e.IsSame(it.Value());
        if (!here) continue;
        ++count;
        GProp_GProps g;
        BRepGProp::LinearProperties(e, g);
        shortest = std::min(shortest, g.Mass());
      }
      if (count >= 3) corners.push_back({BRep_Tool::Pnt(TopoDS::Vertex(ve.FindKey(i))), shortest});
    }
    if (corners.empty()) return put_checked(out, rolled, s->shape, "fillet failed (radius too large?)", true);
    TopoDS_Shape body = rolled;
    for (const auto& [c, shortest] : corners) {
      // Back from the vertex by `setback`, past the rolling ball, short of the next corner's patch.
      double d = std::min(std::max(setback, largest * 1.2), 0.45 * shortest);
      if (d < largest * 1.05) return fail("the edges are too short for setback corners at that size");
      // Cut a ball out of the corner, then put a smooth patch where the ball's face was.
      TopoDS_Shape ball = BRepPrimAPI_MakeSphere(c, d).Shape();
      BRepAlgoAPI_Cut cut(body, ball);
      if (!cut.IsDone() || cut.HasErrors()) return fail("the setback corner couldn't be cut");
      TopoDS_Shape cutted = cut.Shape();
      BRepOffsetAPI_MakeFilling fill;
      std::vector<TopoDS_Face> keep;
      int bounds = 0;
      TopTools_IndexedDataMapOfShapeListOfShape cef;
      TopExp::MapShapesAndAncestors(cutted, TopAbs_EDGE, TopAbs_FACE, cef);
      for (TopExp_Explorer fx(cutted, TopAbs_FACE); fx.More(); fx.Next()) {
        TopoDS_Face f = TopoDS::Face(fx.Current());
        BRepAdaptor_Surface sa(f);
        bool on_ball = sa.GetType() == GeomAbs_Sphere && sa.Sphere().Location().Distance(c) < 1e-6 &&
                       std::abs(sa.Sphere().Radius() - d) < 1e-6;
        if (!on_ball) {
          keep.push_back(f);
          continue;
        }
        // The ball face's edges bound the patch; each is tangent to the face across it.
        for (TopExp_Explorer ex(f, TopAbs_EDGE); ex.More(); ex.Next()) {
          TopoDS_Edge e = TopoDS::Edge(ex.Current());
          int k = cef.FindIndex(e);
          if (k == 0) continue;
          TopoDS_Face other;
          for (TopTools_ListIteratorOfListOfShape it(cef(k)); it.More(); it.Next())
            if (!it.Value().IsSame(f)) other = TopoDS::Face(it.Value());
          if (other.IsNull()) fill.Add(e, GeomAbs_C0);
          else fill.Add(e, other, GeomAbs_G1);
          ++bounds;
        }
      }
      if (bounds < 3) return fail("the setback corner has no clean outline");
      fill.Build();
      if (!fill.IsDone()) return fail("the setback corner couldn't be filled");
      BRepBuilderAPI_Sewing sew(1e-4);
      for (const TopoDS_Face& f : keep) sew.Add(f);
      sew.Add(fill.Shape());
      sew.Perform();
      TopoDS_Shape sewn = sew.SewedShape();
      TopoDS_Shell shell;
      int shells = 0;
      for (TopExp_Explorer sx(sewn, TopAbs_SHELL); sx.More(); sx.Next()) {
        shell = TopoDS::Shell(sx.Current());
        ++shells;
      }
      if (shells != 1) return fail("the setback corner didn't close up");
      ShapeFix_Solid fix;
      fix.Init(BRepBuilderAPI_MakeSolid(shell).Solid());
      fix.Perform();
      body = fix.Solid();
      if (volume_of(body) < 0) body.Reverse();
    }
    return put_checked(out, body, s->shape, "setback corners failed", true);
  });
}

// Cleans up a shape read from a file (the import options): flags 1 = repair (ShapeFix), 2 = rebuild edge curves and
// make their tolerances agree, 4 = sew open faces into shells (closed ones into solids), 8 = merge faces and edges
// that lie on the same surface or curve. Any step that fails leaves the shape as it was before that step.
// `budget`: seconds the repair may take (0 = no limit). Past it, the repair runs again without its slowest part
// (fixing self-intersecting wires, #21) with the same budget, and past that too the shape stays unrepaired; `cut`
// is then 1 (the faster repair was used) or 2 (no repair).
// For each of `after`'s faces (a repair of `before`), the index of the face of `before` it came from, else UINT32_MAX:
// the same face; else the one face of `before` on the same surface; else the face a point inside it lies on.
int sk_match_faces(const SkShape* before, const SkShape* after, uint32_t* index, size_t n) {
  return guard([&] {
    for (size_t i = 0; i < n; ++i) index[i] = UINT32_MAX;
    TopTools_IndexedMapOfShape old_faces, new_faces;
    TopExp::MapShapes(before->shape, TopAbs_FACE, old_faces);
    TopExp::MapShapes(after->shape, TopAbs_FACE, new_faces);
    std::map<const Geom_Surface*, std::vector<int>> on_surface;
    for (int k = 1; k <= old_faces.Extent(); ++k) {
      TopLoc_Location loc;
      Handle(Geom_Surface) g = BRep_Tool::Surface(TopoDS::Face(old_faces(k)), loc);
      if (!g.IsNull()) on_surface[g.get()].push_back(k);
    }
    std::vector<Bnd_Box> boxes;  // made when first needed
    for (int k = 1; k <= new_faces.Extent() && size_t(k) <= n; ++k) {
      if (stop_now()) return fail("import canceled");
      const TopoDS_Face& f = TopoDS::Face(new_faces(k));
      int same = old_faces.FindIndex(f);
      if (same > 0) {
        index[k - 1] = uint32_t(same - 1);
        continue;
      }
      TopLoc_Location loc;
      Handle(Geom_Surface) g = BRep_Tool::Surface(f, loc);
      auto it = g.IsNull() ? on_surface.end() : on_surface.find(g.get());
      if (it != on_surface.end() && it->second.size() == 1) {
        index[k - 1] = uint32_t(it->second[0] - 1);
        continue;
      }
      // A point well inside the face, from a grid over its parameters.
      Standard_Real u0, u1, v0, v1;
      BRepTools::UVBounds(f, u0, u1, v0, v1);
      BRepTopAdaptor_FClass2d inside(f, 1e-7);
      gp_Pnt p;
      bool found = false;
      for (int step = 2; step <= 8 && !found; step *= 2)
        for (int a = 1; a < step && !found; ++a)
          for (int b = 1; b < step && !found; ++b) {
            gp_Pnt2d uv(u0 + (u1 - u0) * a / step, v0 + (v1 - v0) * b / step);
            if (inside.Perform(uv) != TopAbs_IN) continue;
            p = BRep_Tool::Surface(f)->Value(uv.X(), uv.Y());
            found = true;
          }
      if (!found) continue;
      if (boxes.empty()) {
        boxes.resize(size_t(old_faces.Extent()));
        for (int j = 1; j <= old_faces.Extent(); ++j) BRepBndLib::Add(old_faces(j), boxes[size_t(j - 1)]);
      }
      TopoDS_Vertex vx = BRepBuilderAPI_MakeVertex(p);
      double best = 1e-3;
      for (int j = 1; j <= old_faces.Extent(); ++j) {
        Bnd_Box box = boxes[size_t(j - 1)];
        box.Enlarge(1e-3);
        if (box.IsOut(p)) continue;
        BRepExtrema_DistShapeShape d(vx, old_faces(j));
        if (d.IsDone() && d.Value() < best) {
          best = d.Value();
          index[k - 1] = uint32_t(j - 1);
        }
      }
    }
    return 0;
  });
}

int sk_heal(const SkShape* s, int flags, double budget, int* cut, SkShape** out) {
  return guard([&] {
    *cut = 0;
    TopoDS_Shape r = s->shape;
    if (r.IsNull()) return fail("empty shape");
    if (flags & 4) {
      try {
        BRepBuilderAPI_Sewing sew(1e-3);
        sew.Add(r);
        sew.Perform();
        TopoDS_Shape sewn = sew.SewedShape();
        if (!sewn.IsNull() && r.ShapeType() != TopAbs_SOLID) {
          if (sewn.ShapeType() == TopAbs_SHELL && BRep_Tool::IsClosed(TopoDS::Shell(sewn))) {
            ShapeFix_Solid fix;
            fix.Init(BRepBuilderAPI_MakeSolid(TopoDS::Shell(sewn)).Solid());
            fix.Perform();
            if (!fix.Solid().IsNull()) sewn = fix.Solid();
          }
          r = sewn;
        }
      } catch (const Standard_Failure&) {
      }
    }
    if (flags & 2) {
      try {
        TopoDS_Shape c = r;
        BRepLib::BuildCurves3d(c);
        BRepLib::SameParameter(c, 1e-5, Standard_True);
        r = c;
      } catch (const Standard_Failure&) {
      }
    }
    if (flags & 1) {
      for (int pass = 0; pass < 2; ++pass) {
        bool stopped = false;
        try {
          Handle(ShapeFix_Shape) fix = new ShapeFix_Shape(r);
          if (pass == 1) fix->FixWireTool()->FixSelfIntersectionMode() = 0;
          Handle(SkProgress) progress = new SkProgress();
          with_deadline(budget, [&] {
            fix->Perform(progress->Start());
            stopped = stop_now();
            return 0;
          });
          if (!stopped && !fix->Shape().IsNull()) r = fix->Shape();
        } catch (const Standard_Failure&) {
        }
        if (!stopped) break;
        *cut = pass + 1;
        if (g_cancellable && g_cancel.load()) return fail("import canceled");
      }
    }
    if (flags & 8) {
      try {
        ShapeUpgrade_UnifySameDomain unify(r, Standard_True, Standard_True, Standard_False);
        unify.Build();
        if (!unify.Shape().IsNull()) r = unify.Shape();
      } catch (const Standard_Failure&) {
      }
    }
    BRepTools::Clean(r);
    return put(out, r);
  });
}

}  // extern "C"
