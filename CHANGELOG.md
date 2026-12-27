# Changelog

How versions are numbered: [`docs/versioning.md`](docs/versioning.md). Newest first.

## 0.15.0
**Film and architecture studio lighting with real shadows, volumetric fog and soft bloom, plus first-person Walkthrough Mode, a non-destructive Animation Timeline, animated glTF 2.0 export, and direct MP4/WebM/PNG/EXR/GIF video export.**

### New
- **Film and architecture scene lighting (Visualization ▸ Lights):** place Panel, Spotlight, Tubelight, and Bulb lights
  directly in the 3D scene with luminous intensity (lumens), Kelvin color temperature and RGB color picker, softness,
  beam spread, dimensions, roll, max distance, and shadow casting. Includes six one-click studio presets (3-Point
  Studio, Dramatic Rim, Arch Daylight, Product Softbox, Warm Interior, Clear), Items list integration (eye toggles on
  and off), and a direct 3D viewport gizmo with X/Y/Z move arrows and a surface-snapping aim target diamond. Thanks
  [@jgjd691995](https://github.com/jgjd691995) (#211).
- **Real body-to-body soft shadows, Volumetric Fog, and Soft Bloom:** real-time shadow mapping casts soft shadows
  between bodies from Sunlight and up to three shadow-casting Spotlights or Panel lights, paired with GPU Volumetric
  Fog (Global or Zone bounding box with shadow-mapped light shafts, works in both perspective and orthographic views)
  and Soft Bloom in Visualization ▸ Environment settings. Thanks [@jgjd691995](https://github.com/jgjd691995) (#211).
- **First-person architectural Walkthrough Mode:** walk smoothly through models and interiors from Visualization ▸
  Camera with WASD/Arrow movement, Q/E vertical lift, Shift sprint, mouse-drag look-around, adjustable speed, optional
  wall and floor collision, and one-click Reset/Done. Thanks [@jgjd691995](https://github.com/jgjd691995) (#212).
- **Non-destructive Animation Timeline and 3D Camera Path:** open the collapsible bottom Timeline dock to record smooth
  Catmull-Rom camera paths (with Look-At Free/Point/Body, per-shot easing, clickable 3D viewport waypoints, and quick
  presets for Turntable Spin, Hero Push-In, Orbit & Reveal, and From Saved Views) and animate body or folder
  Move/Spin/Scale/Opacity without touching CAD History, with one-click Reset back to the resting CAD pose. Thanks
  [@jgjd691995](https://github.com/jgjd691995) (#212).
- **Video, Frame Sequence, and animated glTF 2.0 export:** export Timeline animations, 360° Turntables, or Saved Views
  Tours to MP4 (H.264) and WebM (VP9) via `ffmpeg`, or natively on every platform to PNG Frame Sequence, 32-bit HDR
  OpenEXR Sequence, and Animated GIF at 720p, 1080p, 4K, or Viewport resolution with Fast Preview and responsive Cancel.
  Exporting to Binary glTF (`.glb`) now embeds valid glTF 2.0 node animations for game engines and web viewers. Thanks
  [@jgjd691995](https://github.com/jgjd691995) (#212).

## 0.14.34
**Shell hollows circle-to-slot lofts, Offset Face pushes chamfered and angled faces inwards, Move/Rotate quick-snaps to other bodies and sketches, and SpaceMouse tells apart driver locks from macOS permissions.**

### New
- **Move/Rotate quick-snap to foreign bodies and sketches:** dragging a Move/Rotate arrow or plane tab now snaps the
  gizmo center onto corners, edge midpoints, face centers, round centers and sketch points on other visible bodies and
  sketches (controlled by Snap to 3D Guide Points). Thanks [@jgjd691995](https://github.com/jgjd691995) (#225).

### Fixed
- **Shell on circle-to-slot lofts and lofted ducts:** hollowing a circle-to-slot loft (or a cylinder + loft + slot
  union) now succeeds cleanly both with open ends and as a closed hollow, while walls too thick for the part are still
  refused cleanly. Thanks [@Rafita3D](https://github.com/Rafita3D) (#220) and [@Kennybo](https://github.com/Kennybo)
  (#190).
- **Offset Face inwards on chamfered and angled bodies:** pulling faces inwards on chamfered or beveled bodies (even
  across multi-face chamfer corners, past a chamfer, or on stepped parts) now trims cleanly instead of failing, and
  offsetting all faces of a chamfered body outwards works too. Thanks
  [@jgjd691995](https://github.com/jgjd691995) and [@TMAXELEC](https://github.com/TMAXELEC) (#195).
- **SpaceMouse access diagnostics and unplug cleanup:** Preferences ▸ Input ▸ SpaceMouse now distinguishes an
  exclusive driver lock (`3DconnexionHelper` / `3DxWare`) from missing OS Input Monitoring permissions, updates
  `docs/3d-mouse.md` with macOS troubleshooting steps, and clears the refused state when the device is unplugged.
  Thanks [@CptFunkloch](https://github.com/CptFunkloch) (#191).

## 0.14.33
**Plane-crossing and arc-center sketch snaps, cleaner sketch history, mirrored-body fixes, and Chinese fonts on iOS.**

### New
- **Sketch points at plane-edge crossings and arc centers:** while sketching on or through a body, purple snap points
  now show where the sketch plane cuts a body's edges (including ellipses and splines) and at the center of an arc on
  the plane, controlled by Snap to 3D Guide Points. Edge lookups now walk each body once, making dense models much
  faster. Thanks [@jmtscaff](https://github.com/jmtscaff) (#237).

### Fixed
- **Simplified Chinese text on iOS and iPadOS:** added the iOS PingFang and STHeiti system font paths and picked the
  Simplified Chinese face inside `.ttc` font collections, so Chinese labels no longer show missing-character boxes on
  iPad and iPhone. Thanks [@liuce2997](https://github.com/liuce2997) (#100).
- **Cancelling an empty sketch leaves no History step:** backing out of a new sketch before drawing its first curve now
  drops the blank creation step from History and reuses the sketch name. Thanks
  [@KayXin](https://github.com/KayXin) (#241).
- **Offset Edge on an open chain follows the pull direction:** pulling an open chain to the negative side now places
  the offset on that side instead of always offsetting to the positive side. Thanks
  [@jmtscaff](https://github.com/jmtscaff) (#250).
- **Offset Face on a mirrored body pulls outwards:** faces on mirrored bodies can now be offset outwards as well as
  inwards. Thanks [@jmtscaff](https://github.com/jmtscaff) (#243).
- **Rotate, Revolve and Circular Pattern about a mirrored body's flat face:** turning about a mirrored body's flat face
  now goes in the face's outward-normal direction instead of backwards. Thanks
  [@jmtscaff](https://github.com/jmtscaff) (#245).

## 0.14.32
**Guide lines stay visible when you snap onto circles, arcs and other curves.**

### Fixed
- **Sketch guide lines on circles and curves:** moving along a horizontal or vertical guide line onto a circle, arc,
  ellipse, polygon, spline, body edge or another sketch's curve now keeps the guide line drawn and snaps right to the
  crossing, instead of dropping the guide line on contact. Thanks
  [@jgjd691995](https://github.com/jgjd691995) (#239).

## 0.14.31
**Mirror faces, change an Extrude's profiles, and a better Visualization.**

### New
- **Mirror takes faces as well as bodies,** so a hole or a boss can be mirrored within its body. The result shows before
  you apply it, each pick has a badge, and a card holds To Mirror, the plane and Keep Original. Open its step in History
  to change any of them. Thanks [@jmtscaff](https://github.com/jmtscaff) (#218).
- **Extrude steps: change the profiles.** Open the step to add or remove sketch profiles, or clear them all, from its
  card or in the view. Thanks [@jmtscaff](https://github.com/jmtscaff) (#223).
- **Sunlight** in an environment's settings lets the sun shine on the model itself, with highlights that are small and
  bright on polished surfaces and wide on rough ones. Light Intensity now goes from 0.1 to 5. Thanks
  [@jgjd691995](https://github.com/jgjd691995) (#228).
- **Metalness, and a picture's size on each axis.** Every plain or picture material has a Metalness slider, the default
  one a Roughness slider too, and a picture can be stretched along X, Y and Z on its own. The settings
  show with a face picked too, as a click in the view does. Thanks
  [@jgjd691995](https://github.com/jgjd691995) (#230).
### Changed
- **An open History step shows its tool's button,** with Cancel and Done beside it. The button hides and shows the card.
  Thanks [@jmtscaff](https://github.com/jmtscaff) (#221).
- **Drawing in an earlier sketch is quicker:** only the steps after it are worked out again. Thanks
  [@jmtscaff](https://github.com/jmtscaff) (#222).
- **Field of View changes the perspective, not the size.** The camera moves in or out with it, so the model stays as big as
  it was. Thanks [@jgjd691995](https://github.com/jgjd691995) (#229).
### Fixed
- **Light Temperature colors the light, not the picture.** The background, what a shiny surface mirrors and what glows by
  itself keep their own colors. Thanks [@jgjd691995](https://github.com/jgjd691995) (#227).
- **Floor shadows:** none when you look from below the floor, none from bodies under the XY plane (a table catches them
  instead), and only the upper part of a body that goes through it casts one. Over a panorama, overlapping shadows no
  longer add up. Thanks [@jgjd691995](https://github.com/jgjd691995) (#228).
- **Materials made from a picture follow Roughness and Opacity.** They always looked matte, and the picture vanished as soon
  as they were see-through. Thanks [@jgjd691995](https://github.com/jgjd691995) (#230).
- **Depth of field no longer glows around things.** What's in focus keeps a clean edge and doesn't color what's behind it.
  Thanks [@jgjd691995](https://github.com/jgjd691995) (#229).
- **Isolate from the Items list keeps everything you picked,** a sketch and a body together too. A right-click used to
  isolate only the row under the pointer. Thanks [@jgjd691995](https://github.com/jgjd691995) (#232).
- **Move's center dot snaps to the center of a circle or an arc** when you drag it over a round edge or sketch curve. Thanks
  [@jgjd691995](https://github.com/jgjd691995) (#226).
- **The iPad and iPhone file picker offers more files.** Files whose type another app calls 3D content or an archive, as a
  3MF can be, were left out. Not yet tried on a real iPad. Thanks Damonte.
- **Shell says so when it can't follow a body's curved faces,** as on a loft from a circle to a slot, instead of blaming
  the thickness. Hollowing those bodies is still to come. Thanks [@Rafita3D](https://github.com/Rafita3D) (#220).

## 0.14.30
**Sketches snap to the whole model, better pen and touch, and picking faces with a box.**

The pen, touch and iPad changes have only been tried with simulated pens and fingers, not yet on a real iPad or stylus.
Tell us how they feel on yours: [open an issue](https://github.com/jackharvest/shapecraft/issues).
### New
- **Sketches snap to the whole model.** Drawing tools catch corners, edges, middles and centers of bodies above or below
  the sketch, and the curves of other sketches. Translate can take a whole sketch by one of its points and put it on the
  model. Thanks Speak3D.
- **Keep a size as it is.** Click a sketch size and then the open padlock beside it to lock it without typing. Thanks
  kryptoniite.
- **Pick faces with a box.** Press F while dragging it to take the faces you can see, or everything right through in
  X-Ray. A box that holds only faces says so. Thanks DavidB63.
- **Translate snaps to more:** the middle of a face, and the centers of holes and round edges. Thanks DavidB63.
- **Pattern - Circular turns around what you drop its dot on,** a cylinder or an edge, and one face of a boss or groove
  is enough to repeat all of it. Thanks kryptoniite.
- **Line with the pen switches to an arc** with a quick back and forth, and back again. Preferences ▸ Tablet turns it
  off. Thanks kryptoniite.
- **More choices in Preferences ▸ General,** all off until you want them: hide edges where faces join smoothly, let a
  picked flat face start Extrude, leave the sketch with a click on nothing, turn the view to the plane you pick for a
  sketch tool (thanks kryptoniite), and a Select button that puts the tool down (thanks Speak3D).
### Changed
- **Drawing tools start on the face or plane you picked.** Thanks [@KayXin](https://github.com/KayXin) (#217) and
  [@jgjd691995](https://github.com/jgjd691995).
- **Separate shapes extruded together become a body each.** Projects you already have keep theirs as they were. Thanks
  kryptoniite.
- **Hold a pen still and lift for the right-click menu,** now on from the start, for pens without a button. Thanks
  BAR x SUK.
### Fixed
- **Scaled and offset domes keep their rims, tips and volume** when a project is opened again, and can be cut, joined and
  exported. A hollow of that shape inside a body stays hollow. A rare dome can still give a bad cut. Thanks
  [@jgjd691995](https://github.com/jgjd691995) (#157).
- **A rectangle drawn from its center stays centered** when you change its size. Thanks kryptoniite and Shinzo Abe.
- **Distances from a sketch to a body's edge** work for points too, and for edges above or below the sketch. Thanks
  Shinzo Abe.
- **Pen and touch no longer draw or pick behind a button,** a label or the gap beside one. Thanks kryptoniite.
- **Moving the view with a finger leaves an unfinished line** where the pen left it. Thanks kryptoniite.
- **iPad: the dashboard and projects keep clear of the date, Wi-Fi and battery,** and New and Import take a tap anywhere
  on them. Thanks kryptoniite.
- **The on-screen keyboard stays up while you type Text,** and the Add Text card can be dragged by its title. Thanks
  kryptoniite.

## 0.14.29
**3D mice, softer and warmer studio light, camera tours, and Shell at rounded rims.**
### New
- **3D mouse.** A 3Dconnexion SpaceMouse turns, pans and zooms the view, and its buttons fit the model and open the
  standard views. Speed and directions are in Preferences ▸ Input. It hasn't been tried on a real device yet, so
  tell us how yours does: [docs/3d-mouse.md](docs/3d-mouse.md). Thanks [@CptFunkloch](https://github.com/CptFunkloch) (#191).
- **Light Temperature and Light Softness** in an environment's settings: warm or cool light, and harder or softer
  shadows. Thanks [@jgjd691995](https://github.com/jgjd691995) (#211).
- **Turntable and Play Saved Views** in the View menu move the camera by themselves, handy for a screen recording.
  Thanks [@jgjd691995](https://github.com/jgjd691995) (#212).
### Fixed
- **Shell opens faces with a filleted, chamfered or round rim** that it used to refuse. Thanks
  [@Kennybo](https://github.com/Kennybo) (#190).
- **Scaled domes: one cause of a missing rim is fixed** when a project is opened again. A reopened dome can still
  measure the wrong volume; the rest of the fix comes in the next version. Thanks
  [@jgjd691995](https://github.com/jgjd691995) (#157).
- **Project's Cancel button** is no longer drawn over the selection's measurements.

## 0.14.28
**Align snaps, value fields you can click into, Project takes other sketches' curves, and a pacman repository.**
### New
- **Rotate Around Axis turns faces and edges too,** along with bodies, in one step. Each pick has its badge, the card
  holds To Rotate, Axis, Angle and Copy, and the History step opens the tool again. Thanks
  [@jmtscaff](https://github.com/jmtscaff) (#215).
- **Project copies another sketch's curves.** With Project (P), click the lines, arcs and other curves of any visible
  sketch to copy them into the one you're drawing. Drawing tools also snap to the other sketch's end points, midpoints
  and centers. Thanks [@Rafita3D](https://github.com/Rafita3D) (#201).
- **Align snaps while you drag.** The piece catches where the sides or centers of the two faces line up, with a purple
  line to show it. Thanks [@jgjd691995](https://github.com/jgjd691995) (#207).
- **Install with pacman.** Arch, CachyOS and friends have a signed repository, so ShapeCraft updates with the rest of
  the system. Thanks [@johanl19](https://github.com/johanl19) (#133).
### Changed
- **Value fields take the mouse like any text field.** Click to place the cursor, drag or double-click to select, and
  move with the arrow keys, so 767.09+5 is easy to type. Thanks [@jgjd691995](https://github.com/jgjd691995) (#209).
- **Every running modeling tool shows its own button,** with its options mark and Cancel in the same place. Thanks
  [@jmtscaff](https://github.com/jmtscaff) (#213).
### Fixed
- **Offset Face keeps its value** when you switch its Distance Type to Offset. Thanks
  [@jgjd691995](https://github.com/jgjd691995) (#209).
- **A picked face or edge in Align can be let go or swapped** by clicking again, its highlight comes back, and picked
  edges are as clear as faces. Thanks [@jgjd691995](https://github.com/jgjd691995) (#207).
- **A typed sketch angle that fits is no longer refused** when a line ends on something locked: the corner moves
  instead. Thanks [@jmtscaff](https://github.com/jmtscaff) (#208).
- **A sketch whose step can't be rebuilt no longer opens** and breaks the steps after it. ShapeCraft says which step
  failed. Thanks [@jmtscaff](https://github.com/jmtscaff) (#214).

## 0.14.27
**Scale stretches round walls and tube tops.**
### New
- **Non-uniform Scale on a round wall.** Pull one handle across a cylinder's wall and it turns oval, the hole and the
  height staying as they were. Pull the handle along the wall and the whole thing grows taller or shorter about the
  wall's middle. Follows #205, thanks [@micide0606](https://github.com/micide0606).
- **A tube's top ring scales.** Pick the flat ring at the top of a tube and Scale widens it (or turns it oval), the
  inside and outside walls sloping to meet it.
### Changed
- **The face you're scaling stays picked** while the step is live, so you can see what you're changing.

## 0.14.25
**Fuller patterns, Scale on round walls and holes, faces of several bodies at once, and History scrolls.**
### New
- **Pattern - Linear goes three ways at once.** Copies repeat along X, Y and Z as a grid, each direction with its
  own arrow, distance and quantity. Picked faces (a rib, a hole) can be patterned inside their own body, and Union,
  Subtract and Intersect work on whichever bodies the copies land on. The full card is there, and the step reopens
  from History. Thanks [@jmtscaff](https://github.com/jmtscaff) (#204).
- **Pattern - Circular gets the same treatment:** faces as a feature, a full card with Center, Angle Type and
  Orientation, Results on the bodies the copies land on, and a History step that opens the tool again. Thanks [@jmtscaff](https://github.com/jmtscaff) (#203).
- **The ShapeCraft Discord, a click away.** A Discord button at the top right of the home screen and a ShapeCraft
  Discord entry in the Help menu take you straight to the community for quick help.
### Changed
- **Your trackpad follows your navigation preset.** With Fusion 360 or ShapeCraft Classic picked, a two-finger
  drag pans and Shift turns it into an orbit; ShapeCraft Default also pans with ⌘ or Option. The preset diagram
  shows which keys do what. Thanks [@sephthir](https://github.com/sephthir) (#206).
### Fixed
- **History scrolls.** A long project's steps past the bottom of the History panel can now be reached with the
  mouse wheel or trackpad.
- **Scale works on a round wall and on a hole's rim.** Pick a cylinder's wall and Scale makes it wider or narrower
  about its axis; pick the rim of a hole and that end of the hole grows, the wall tapering to the other end. Both
  used to be refused. Thanks [@micide0606](https://github.com/micide0606) (#205).
- **Faces on several bodies move and offset together.** Move/Rotate no longer moves the whole bodies when the
  picked faces belong to more than one, and Offset Face works on every picked face, not just the first body's.
  Thanks [@jgjd691995](https://github.com/jgjd691995) (#202).
- **Copying a folder keeps the folder.** Move or Rotate with Copy on a whole folder puts the copies in a new
  "Folder 01 (1)" with the same layout. Thanks [@jgjd691995](https://github.com/jgjd691995) (#202).
- **The Move gizmo stays one size** when its center latches onto a near or far point. Thanks [@jgjd691995](https://github.com/jgjd691995) (#202).

## 0.14.24
**The home screen scrolls when you have lots of projects.**
### Fixed
- **Home: projects past the second row can be reached.** Recents and All Projects now scroll with the mouse wheel
  or trackpad (a finger drag on a touch screen), What's new going up with the page, and stop with the last row in
  view. Thanks Dichiara on Discord.

## 0.14.23
**Align by dragging a point, a rib or groove on curved walls, and a Windows crash fixed.**
### New
- **Align by dragging a point.** Hover a face of a body you're aligning to see its snap points (corners, side
  middles, center), then drag one onto another body's face, edge or round end. A click still lines up middles.
  Bodies being aligned show see-through teal until Done. Thanks [@jmtscaff](https://github.com/jmtscaff) (#198).
- **Ribs and grooves on curved walls.** Project as Edge now sends a sketch straight onto a curved face (a vase, a
  cup), cut off at the face's edges, and Offset Face turns that strip into a rib (outwards) or a groove (inwards)
  without touching the rest of the wall. Thanks [@jmtscaff](https://github.com/jmtscaff) (#200).
- **Lock sketch points.** Line ends, corners, centers and spline points can be locked (padlock under a picked
  point, or Lock with ⇧L). A locked point turns green and stays put while the sketch solves around it. Thanks [@jmtscaff](https://github.com/jmtscaff) (#193).
### Changed
- **Rectangles can turn.** A drawn rectangle keeps square corners but no longer has to stay level: drag a corner
  and it rotates. It shows no constraint badges while its four sides still close up. Thanks [@jmtscaff](https://github.com/jmtscaff) (#194).
- **Rotate Around Axis takes whole bodies,** picked before or after the axis, with badges you can click to let a
  pick go, and a see-through ghost where the body was while it turns. Thanks [@jmtscaff](https://github.com/jmtscaff) (#197).
- **Always Show Dimensions now does something.** Off, a locked dimension shows only when one of its pieces is
  picked; on, they all show. Thanks [@jmtscaff](https://github.com/jmtscaff) (#196).
### Fixed
- **Windows: a crash after minimizing on OpenGL.** A couple of early exits could leave a good GPU stuck on
  OpenGL for good, where minimizing could crash ShapeCraft. Graphics that were skipped get a fresh try on each new
  version, our own errors no longer count against your graphics card, and Windows no longer tries Apple's Metal
  first. Thanks [@jgjd691995](https://github.com/jgjd691995) (#199).
- **Typing an angle or a polygon's sides opens one value field,** not a second one on a length. Thanks [@jmtscaff](https://github.com/jmtscaff) (#192).

## 0.14.22
**Updates install without scripts, and every download can be checked.**
### Changed
- **Plain version numbers.** Releases are now tagged `v0.14.22` rather than `v0.14.22-alpha`: a 0.x number already
  says ShapeCraft is young, and launchers and package managers hide versions with a label. Updating works the same.
- **Updates install with ShapeCraft's own small helper program** instead of a script. On Windows that was a hidden
  PowerShell window, which some antivirus tools flag; now nothing like it runs. The helper still waits for
  ShapeCraft to close, swaps the new version in and reopens it if you asked.
- **Releases sign their checksum list.** `SHA256SUMS.txt.asc` sits beside `SHA256SUMS.txt`, signed with the key at
  https://jackharvest.github.io/shapecraft/shapecraft.asc, which also signs the apt and rpm repositories.

## 0.14.21-alpha
**Union never loses parts.**
### Fixed
- **A Union with a surface in it no longer makes parts vanish.** Joining an imported part made of open surfaces
  (a speaker cone, say) with solids kept only the solids and dropped the rest. Union, Subtract and Intersect now stop
  right away with "Operation failed because the resulting body would be non-manifold." and leave every body as it
  was. Thanks jgjd691995 on Discord.
- **Bodies a Union didn't join stay in their folder** instead of moving to the top of Items.

## 0.14.20-alpha
**Translate shows what it snaps to, and the grid lock holds.**
### Changed
- **Translate shows its snap points.** The part's corners, edge middles and face centers show as purple dots, and
  once the start point is picked the part follows the pointer from point to point, with the original see-through
  where it was and a Copy switch on the arrow. Dragging the Move gizmo's center also lands on corners and edge
  middles. Thanks DavidB63 on Discord.
### Fixed
- **Lock Grid Size locks the grid you see.** The drawn grid keeps the locked spacing at any zoom, and the grid button
  shows a padlock. Thanks Damonte on Discord.
- **Zooming in no longer flies into the model.** The wheel and pinch close in on the surface under the pointer and
  slow down there. Thanks Speak3D on Discord.

## 0.14.19-alpha
**Align shows its arrows right away.**
### Changed
- **Align shows the move arrows as soon as you pick the target.** The piece lands on the target face with two arrows,
  a tab and a turning handle in that face's plane (on an edge: an arrow along it and a turn around it), plus the Flip
  badge. Slide and turn it there, flip it, then Done keeps it all as one "Align" step; Cancel takes it all back. The
  pieces being aligned show see-through, and an edge picked before Align is the one it lines up. Thanks
  [@jgjd691995](https://github.com/jgjd691995).

## 0.14.18-alpha
**Big projects open without freezing and stay drawn up close.**
### Changed
- **Fillet and Chamfer can replace an existing round (ShapeCraft Extras).** With ShapeCraft Extras on, picking a side
  edge of a rounded edge takes that round off and puts the new fillet or chamfer in its place, one edge or many, sharp
  and rounded edges together; the ends of a round leave it on. Edges that won't round in one pass now go one after the
  other, as doing them by hand does. Thanks [@jmtscaff](https://github.com/jmtscaff) (#189).

### Fixed
- **Opening a large project no longer freezes the window.** The project is read in the background behind an "Opening"
  card with a Cancel button, so the system doesn't call ShapeCraft "not responding" while it loads. Thanks
  [@jgjd691995](https://github.com/jgjd691995) (#187).
- **Zooming in close no longer makes the rest of a big project disappear.** The view now always reaches the farthest
  shown body, however close you zoom in or whichever side you look from. Thanks
  [@jgjd691995](https://github.com/jgjd691995) (#186, #185).
- **Extruding a sketch on a hidden body makes a new body** and leaves the hidden one as it was, instead of joining the
  two. Thanks [@jgjd691995](https://github.com/jgjd691995) (#185).
- **Typing an angle between chained lines keeps the shape closed.** The lines joined to the turned one come along, and
  a locked line in the way refuses the angle instead of being pulled apart. Thanks
  [@jmtscaff](https://github.com/jmtscaff) (#188).

## 0.14.17-alpha
**Plugins do several things at once, and double-clicked CAD files open in ShapeCraft.**
### New
- **Double-click a STEP, IGES, Parasolid, STL, OBJ, 3MF, DXF or .shapr file to open it in ShapeCraft** (or drop it on
  the app's icon, or pick ShapeCraft under "Open with"). It comes in as a project of its own, named after the file. On
  Windows and Linux, ShapeCraft is offered for these files without taking over the app they already open with.
  Thanks [@CptFunkloch](https://github.com/CptFunkloch) (#182).
- **Drag several picked sketch curves together.** With two or more curves picked, pressing on one of them moves them all
  by the same amount, live, as far as their constraints allow; curves joined to them stretch to follow, the pick stays
  and one Undo puts it back. **Select All (⌘A) in a sketch picks all its curves.** Thanks
  [@jmtscaff](https://github.com/jmtscaff) (#184).
- **Drag any sketch dimension out of the way.** Angles, radii and diameters, offsets, an ellipse's radii and an arc's
  sweep can be moved like lengths: a radius turns around its circle, an angle slides around its corner, and where you
  put them is saved with the project. Thanks [@jmtscaff](https://github.com/jmtscaff) (#172).
### Changed
- **A plugin runs several actions at the same time.** Asking Generative Render for another picture while one is on its
  way no longer answers "still busy": up to eight run side by side, and more wait their turn. Cancel stops the ones
  running, and each request gets back the pictures it made.
- **Edit Sketch in an item's menu opens the sketch where it sits in the History,** as a click on its row does: the
  steps after it wait and are rebuilt from the edited sketch, and a sketch that's open is finished first. Thanks
  [@jmtscaff](https://github.com/jmtscaff) (#179).
- **Offset Edge's Chain takes the outline you clicked beside.** From one curve it offsets the outline of the area on
  that side, a divider across a shape included, and only that area's part of a side that runs on past it. From a
  divider it takes everything connected; construction lines stay out. An area being offset is outlined in orange
  rather than filled, and the sketch's tools stay up. Thanks [@jmtscaff](https://github.com/jmtscaff) (#180).
- Angles between lines that don't touch have more tests: wide angles hold without shrinking the lines, and a kept angle
  survives editing or resizing a line. Thanks [@jmtscaff](https://github.com/jmtscaff) (#183).
- **Assistants using ShapeCraft's MCP server get plugin runs answered side by side,** and a plugin run they start no
  longer holds up the window.

### Fixed
- **Trimmed and mirrored sketches extrude to solids that take fillets and chamfers.** Trimming a circle at a line it
  only touches cuts right at the touch point and keeps the corner joined. A straight side drawn in pieces (two
  mirrored halves) extrudes to one face, areas side by side extrude with no wall between them, and a line left inside
  an area (a center line) no longer becomes a paper-thin wall in the solid. A point snapped onto a line also lines up
  with the points around it, so a line ended on an axis comes out exactly level. Thanks
  [@jmtscaff](https://github.com/jmtscaff) (#181).

## 0.14.16-alpha
**History steps you can pull and see change as you go, dimensions that lie in their sketch, holes you can copy, and Offset
Face that works on imported panels.** Most of this version comes from @jmtscaff: thank you!
### New
- **Copy a hole.** With faces picked, Move/Rotate offers Copy as it does for parts: pick a hole's wall (and its floor, if it
  has one), turn Copy on and pull, and the same part gets another hole (thanks @jgjd691995, #161).
- **Polygons with any number of sides.** Right after drawing one, click "6 sides" and type the number you want. Its radius
  can be typed on the polygon too, measured to the corners (Outer) or to the sides (Inner) (thanks @Gmayuso, #169).
- **Use a part's edges in a sketch on its face.** They can be picked and take Parallel, Perpendicular, Equal, Concentric,
  Tangent and Coincident, and a line can be dimensioned from an edge parallel to it (thanks @jmtscaff, #163 and #178).
### Changed
- **Dimensions lie in the plane of their sketch** and stay there when the view turns, so they no longer look as if they
  float off it (thanks @jmtscaff, #154).
- **Pulling the handle of a step opened from History shows the part changing while you pull,** not only when you let go
  (thanks @jmtscaff, #166).
- **A step you hover or open tints only what it made,** follows your changes, and leaves the display mode alone (thanks
  @jmtscaff, #165 and #168).
- **A step's card and its handles always show the same values** (thanks @jmtscaff, #164).
- **Return or a click away keeps a step's edits, Esc drops them** (thanks @jmtscaff, #170).
- **A click on empty space finishes the running tool,** as Done does, in sketches too. With nothing to make yet it leaves the
  tool, and a number you're typing is taken first (thanks @jmtscaff, #174).
- **Union, Subtract and Intersect wait for you to click the parts** when you start them with nothing picked.
- **Fillet and Chamfer: after a pull, click more edges to add them to the same step,** and the arrow can always be grabbed
  again (thanks @jmtscaff, #175 and #177).
- **Union and Subtract with many parts are much faster.** Joining the 50 parts of a detailed drone took almost two minutes
  and now takes 18 seconds on the same computer.
### Fixed
- **Dragging a shape keeps the sizes you gave it.** A typed length, radius or angle used to be overwritten by the drag; now
  the shape moves instead, and a note says so when its dimensions hold it in place (thanks @jmtscaff, #173).
- **Offset Face works on imported panels.** Parts from STEP files whose corners are slightly rounded off were refused with
  "The face can't move that far", and some longer walls kept a seam line (thanks @jgjd691995, #162).
- **Rounded tips and dimples keep their shape** in saved projects and STEP files. Parts with a lens-like end or the dimple
  of a drill could come back swollen or cut short; projects saved with such parts open right again.
- **Volumes and areas of large parts are exact** instead of an estimate marked with ≈, and come up about twice as fast.
- **Parts that don't touch can always be joined.** Union refused some of them.
- **STEP export writes every repeated part.** In projects with repeated parts, the first of each kind could be missing
  from the file.
- **Some rounded ends came back from STEP files wrapped twice,** which threw off the part's volume and area.
- **Angles between lines that don't touch** are drawn where the lines would cross and keep their value (thanks @Rafita3D,
  #171). Angles like that now also come in with projects and go out with them.
- **A Union no longer leaves a loose line in a face** (thanks @jmtscaff, #167).

## 0.14.15-alpha
**Trim works on any sketch you can see, and parts in projects from earlier versions come in where they belong, with their
names, folders and colours.**
### Changed
- **Trim and Extend reach the lines of any visible sketch,** not only the one that is open (thanks @micide0606, #176).
- **Sketch on a plane that already has a visible sketch carries on with that sketch** instead of starting an empty one
  on top of it.
- **Changes to a finished sketch stay in its own step in History,** rather than adding a step at the end.
- **History stays readable while you sketch.** Its steps dim only while a tool such as Trim is running.
### Fixed
- **Copied, moved, mirrored and split parts from older projects are where they belong,** under the right names, in the
  right folders and in the right colours, single faces included. Some were missing, doubled or out of place.
- **Rounded parts that were left out come in.** Fillets that run along other fillets, or only part of the way round a
  ring, could not be read.
- **Imported shapes are truer:** small caps and dimples no longer blow up into egg shapes, coiled pipes are smooth all
  the way along, holes in rounded faces stay holes, and rims cut in two go the right way round.
- **Temporary files a crashed session left behind are cleared** the next time a project is opened. For large projects
  they were gigabytes.
- **The pen and finger guide shown at first start on tablets** no longer runs off the side of its card.

## 0.14.14-alpha
**Imported projects look the way they were made: pictures on parts, true colours, hidden folders that stay hidden.**
### New
- **Pictures placed on a part's face come in,** with their size, place and opacity. They are listed in their folders
  with a small preview of the picture, next to their opacity; click that for a slider.
- **Isolate works on anything in Items:** folders, sketches, planes, axes and pictures too. Everything left out goes dim
  in the list, what you add while isolating shows, and the Isolate button turns white with a ✕ to leave.
- **Zoom to, in the menu of every row in Items,** folders included.
### Changed
- **Colours are true on Macs and iPhones with wide-colour screens.** They looked more vivid than in exports and on
  other screens.
- **Shaded parts catch the light a little,** and picked and hovered parts keep their shading instead of going flat.
- **Lines, points and dashes are sharper on high-resolution screens,** and as wide there as on any other.
- **While you sketch, the parts around the sketch step back,** and the grid and axes show over them.
- **Tiny edges of far-off parts are left out,** so a large model seen whole no longer turns black with lines.
- **The Bottom view has Y up.**
### Fixed
- **Hiding a folder hides everything in it.** Sketches, planes, axes and pictures in a hidden folder were still drawn
  and could still be picked.
- **Colours come in from projects made in earlier versions,** and mirrored, copied and recoloured bodies have the colour
  they were last given.
- **Copied and split parts keep their names and folders** when a project comes in.
- **Clicks in Items do what you'd expect.** A plain click picks just that row, ⌘ (Ctrl) adds or takes one away, ⇧ picks
  the rows between, and a click on the name of a picked row renames it.
- **Outlines behind thin plates no longer show through** from far off.
- **Picked rows are readable when hidden,** and so are the folder arrows and the filter bar in the Light theme.
- **Opening a project leaves nothing picked.**
- **Dense free-form bodies draw sooner.**

## 0.14.13-alpha
**Very large projects use a fraction of the memory and reopen in about half a minute (thanks jgjd691995 on Discord for
the test projects).**
### New
- **Folders show when something inside them is hidden.** A half-open eye stays on the folder's row in Items, so
  hidden parts are easy to find. Clicking it still hides or shows the folder itself.
### Changed
- **Large projects need far less memory.** The biggest test project (3,017 bodies) settled at 28 GB or more and now
  settles under 5 GB. Repeated parts share one shape, the import reads its file from disk piece by piece, and curved
  parts send less to the graphics card. Every project gains from this, small ones too.
- **Importing them is quicker.** That project is on screen in about a minute and a half and finished in under three,
  down from eight and a half.
- **They reopen quickly.** Bodies and their display are kept in a local cache (3 GB at most, cleared oldest first),
  so the same project opens in about 30 seconds instead of minutes.
- **Saving only writes what changed.** Projects with a great many faces keep their bodies in several smaller files,
  and take up about a quarter of the space. Versions before this one can't open a project saved that way; smaller
  projects save as they always did.
### Fixed
- **Imported bodies stay in their folder.** Some renamed or copied bodies landed loose at the bottom of Items.
- **Imported materials keep their own colour,** built-in ones and those you made yourself. Wood, fabric and the like
  came in pale green when the project didn't set a colour for them.
- **Colours painted on single faces land on the right part** in imported projects.
- **Outlines no longer show through thin walls** when a large model is seen from far off.
- **Offset Face works on turned parts.** Pulling a face outward failed on many bodies that don't stand upright.
- **Duplicating a project keeps its mesh bodies.**
- **Very detailed bodies no longer draw with holes** when their display takes too long to work out.

## 0.14.12-alpha
**Large imported projects come in much truer: rolled edges, thin shells, rings and stitched parts (thanks jgjd691995 on
Discord for the test projects).**
### Changed
- **Reading a large project is faster again.** Copies of one imported part are read once, and pairing parts with their
  history no longer builds every part twice.
### Fixed
- **Faces that go all the way round stay whole.** Rings, cones and round walls next to each other could come in torn,
  doubled or empty where their seams met.
- **Edges that cross a curve's start take the right way round,** so faces of small formed parts no longer turn inside
  out or go missing.
- **Rounded edges follow their true path,** on closed rings and where they meet another surface too.
- **Edges between curved surfaces are placed exactly** instead of through a few far-apart points.
- **Stitched parts with loose edges draw cleanly.** Narrow faces keep their own outline instead of a straight cut.
- **STEP files: faces offset from another surface are no longer dropped,** so thin-shelled parts come in closed.

## 0.14.11-alpha
**Very large .shapr projects open whole, and in minutes (thanks jgjd691995 on Discord for the test projects).**
### New
- **Files on curved surfaces with a sharp crease come in.** Parts built by offsetting such a surface (thin shells,
  cones, formed legs) used to be left out of the import as unreadable.
### Changed
- **Big imports are much faster.** Reading a project is about four times quicker, measuring no longer holds an
  import up on heavy parts, and peak memory on the largest test project fell by about a quarter.
- **Nothing in an import can run on for good.** Drawing one part's faces and measuring it now have time limits; a
  part that passes them is reported or measured from its mesh instead of holding everything else up.
- **Very detailed parts draw with a capped number of triangles,** so one dense part no longer slows the whole view.
### Fixed
- **Imported meshes land at their own size and place.** A mesh stored with a scale used to come in many times too
  big and far away from the rest of the project.

## 0.14.10-alpha
**Sketch dimensions you can drag and delete, sketching straight onto a body's edges, and a round of fixes from your reports.**
### New
- **Sketch: drag a dimension's value out of the way.** Its dimension line, extension lines and arrows follow, and
  nothing it measures moves. Thanks [@jmtscaff](https://github.com/jmtscaff) (#152).
- **Sketch: click a dimension's lock to delete it.** Resting the pointer on a kept value shows a lock beside it;
  clicking it removes just that dimension. Thanks [@jmtscaff](https://github.com/jmtscaff) (#153).
- **Sketch: snap to body edges.** A sketch on a body's face can use that face's edges at once, with no Project step,
  and with Auto-constraining on, an end drawn onto an edge stays linked to it. Thanks [@jmtscaff](https://github.com/jmtscaff) (#159).
- **Extrude steps opened from History can pick a To Object or From Plane target.** Thanks [@jmtscaff](https://github.com/jmtscaff) (#160).
- **Round edges offer their center while sketching.** Aim a sketch tool at the middle of a hole or a disc to start
  there; before a sketch is open, aiming at it lights the flat face around it and shows the center dot. Thanks [@jgjd691995](https://github.com/jgjd691995) (#157).
### Changed
- **Isolate works the expected way:** while isolating, the right-click menus offer Exit Isolation, Show/Hide on a body
  outside the isolation adds it, bodies left out go dim in Items, and a short note says Isolation Mode is on. Thanks [@jgjd691995](https://github.com/jgjd691995) (#157).
- **Windows: a projects folder blocked by Controlled folder access says so,** with where to allow ShapeCraft. Thanks [@jgjd691995](https://github.com/jgjd691995) (#151).
### Fixed
- **Align and Measure take circles that were turned into splines** (by stretching a body with Scale) as round again,
  so circle-to-circle Align works on them. Thanks [@jgjd691995](https://github.com/jgjd691995) (#158, #157).
- **Arc takes a typed sweep** after its first point. Thanks [@jgjd691995](https://github.com/jgjd691995) (#156).
- **Sketch: a size typed on a drawn rectangle's side is kept** as a dimension. Thanks [@jmtscaff](https://github.com/jmtscaff) (#150).
- **Offset: every picked curve is offset** when several are offset at once. Thanks [@jmtscaff](https://github.com/jmtscaff) (#149).

## 0.14.9-alpha
**Big and copy-heavy .shapr projects open the way they were saved (thanks jgjd691995 on Discord for the test projects).**
### Fixed
- **Copies of an imported part land where they belong.** A project that imports a part once and uses it in
  several places, or merges history that does, used to open with copies stacked or missing and parts out of place.
  Each copy now takes its own placement, name, folder and colour.
- **Projects over 4 GB open.** A workspace that big is stored with the ZIP64 extension, which stopped the import
  with "truncated entry" or "bad deflate data". It now opens, and saving it back writes a valid ZIP64 file.
  Unzipped project files up to 16 GB open too.
- **Swept faces from a closed spline** come in whole instead of being left out as unreadable.
- **Imports no longer freeze for good on some parts.** When the geometry kernel stumbled on a damaged part while
  repairing it, its error bookkeeping was left half undone, and a later step of the import could wait for ever.
  The stumble is now handled the kernel's own way, and the part usually still comes in.
- **After Align, Done opens Move/Rotate** with its arrows in the aligned face's plane (or along the aligned edge), so
  the piece can still slide or turn along what it was aligned to.

## 0.14.8-alpha
**The Move, Scale and Pattern handles get a cleaner look, and the iPhone and iPad icon follows the dark and tinted home screens (thanks kryptoniite on Discord).**
### New
- **Dark and tinted app icons on iPhone and iPad** (iOS 18 and later): the icon follows the home screen's Dark and
  Tinted looks.
- **Hovering a Move arrow or turning arrow shows its value and Copy along it** before you drag, and keeps them for a
  moment after the pointer leaves, so Copy is in reach. A plane tab lights up.
### Changed
- **New look for the Move, Scale, Linear and Circular Pattern handles:** each arrow is one rounded outline with a
  chevron head, turning arrows are slimmer with a barb at each end, plane tabs and Scale's hammers have rounded
  corners, and a handle turns light blue under the pointer and deeper blue while in use.

## 0.14.7-alpha
**Touch screens pick and undo the way they should (thanks kryptoniite on Discord for the list), plus three sketching additions.**
### New
- **Sketch: an Offset constraint.** Offset Edge links the copy to its source at one distance, shown as one
  dimension: type a new value and every side of the copy moves. Thanks [@jmtscaff](https://github.com/jmtscaff) (#146).
- **Sketch: the distance between two parallel lines.** Pick both to see their gap and type a value to keep it. It
  reads and writes as an edge-to-edge distance in .shapr files. Thanks [@jmtscaff](https://github.com/jmtscaff) (#148).
- **A picture's opacity from the view:** right-click (or long-press) an inserted picture for Opacity 100/75/50/25 %,
  for tracing over it.
### Changed
- **Construction lines keep their dashes the same size at every zoom**, control-spline polygons too. Thanks
  [@jmtscaff](https://github.com/jmtscaff) (#147).
- **Pen taps pick one thing after another** on a tablet or touch screen (there's no Shift to hold): tap again to
  take one out, tap empty space to clear.
- **Points, corners, centers and spline handles are bigger on touch screens.**
- **Undo while placing a spline's points takes back the last point**, one at a time (Backspace still finishes it).
- **A pen tap on another edge while pulling a Fillet or Chamfer adds it at the same size**, as ⇧-click does with a
  mouse (it started a new fillet at 0 before).
### Fixed
- **Picked faces didn't light up, and labels drifted while zooming, on Windows without a graphics card** (the
  Windows Sandbox, virtual machines). One shader didn't compile with Windows' older shader compiler, so every frame
  with something picked failed to draw and the view froze under the labels. Every picked face now lights up there,
  checked on every build (#126).
- **The on-screen Undo and Redo always looked greyed out.** They light up when there's something to undo or redo.

## 0.14.6-alpha
**Bambu Studio projects that open and slice, quick Offset Face beside threads, and sketching and modeling fixes.**
### New
- **Bodies print in their own material:** the Print panel's Material row picks one per body (PLA, PETG, ABS, TPU…),
  and a Bambu Studio project gives each material that printer's filament preset.
- **Include Tangent Edges** (Fillet and Chamfer) can be turned off: only the picked edges are rounded, and the round
  ends square where the next edge curves away. Thanks [@jon-daemon](https://github.com/jon-daemon) (#116).
- **Extrude has a draft angle handle** from the first pull: it swings on a ring, typed numbers set the angle while it's
  the working handle, and an opened Extrude step shows it too. Thanks [@jmtscaff](https://github.com/jmtscaff) (#143).
- **Sketch:** the origin and a rectangle's center can be picked, constrained and dragged. Thanks [@jmtscaff](https://github.com/jmtscaff) (#135).
- **Plane - Offset** starts from an origin plane's square, in every tool that shows them. Thanks [@jmtscaff](https://github.com/jmtscaff) (#137).
- **Sketch:** R, C, G and I pressed again on the tool they armed go on to its next type. Thanks [@jmtscaff](https://github.com/jmtscaff) (#142).
- **Revolve and Rotate Around Axis take a world axis:** pick the X, Y or Z axis line in the view. Revolve also gets a
  height arrow on the axis that makes the turn rise as it goes (a helix), and it counts past half a turn. Thanks [@jmtscaff](https://github.com/jmtscaff) (#140).
### Changed
- **Show Grid, World Axes and Pinned Measurements** are remembered between projects. Thanks [@jmtscaff](https://github.com/jmtscaff) (#139).
- **Sketch:** only the side or corner being dragged lights up, and a rectangle's dragged corner shows its orange disc.
  Thanks [@jmtscaff](https://github.com/jmtscaff) (#136).
### Fixed
- **Bambu Studio crashed loading a ShapeCraft project.** Projects now carry full printer, process and filament presets
  (taken from Bambu Studio when it's installed), the printable area and height, and each nozzle's reach on two-nozzle
  printers (#131, #145).
- **Every body went to Bambu Studio as PLA Basic** (#132): see Material above.
- **Offset Face beside a thread** took about 24 s and then often failed. A flat face whose neighbours are flat moves in
  about half a second now, and the volume is exact. Thanks [@DavidBHV63](https://github.com/DavidBHV63) (#141).
- **Enter after typing a distance** didn't always apply the step when a button or switch had the keyboard focus; a
  running tool now takes Enter itself. ⌘A, ⌘Z and ⇧⌘Z in a value field edit the field instead of the project, and
  ⌘⌫ and ⌫ delete or suppress an opened step. Thanks [@jon-daemon](https://github.com/jon-daemon) (#138).
- **Sketch: lines drawn out from a circle fell apart** when a length was typed. Their ends now stay on the circle, a
  typed length is kept, the circle keeps its place and size, and a line drawn level, upright or square to the one
  before stays so (with Auto-constraining on). Dragging a corner in a long outline no longer pauses, and outlines
  drawn end to end turn green when finished. Thanks [@jmtscaff](https://github.com/jmtscaff) (#144).
- **Some graphics drivers lit only the first picked face** of several. The pick check no longer indexes its list by a
  variable. Thanks [@micide0606](https://github.com/micide0606) (#126).

## 0.14.5-alpha
**Smaller releases: one download per platform kind.**
### Changed
- **The downloads are:** the Mac universal .dmg, the Windows .msi (x64 and Arm64), the Linux AppImage, .deb and .rpm,
  the Android .apk and the iPhone .ipa. The Windows setup program, the portable zips, the Linux .tar.gz and the Mac
  disk image's two extra copies are gone, so releases build faster. Copies on 0.14.4 already update from these files;
  an older portable Windows copy or unpacked Linux folder offers the download page instead.
- **Move/Rotate:** the gizmo's center can be dragged onto the origin, and off the model it slides along the ground.
  Copy is a switch for the next drag and keeps the last one (pressing it after a move no longer turns that move into
  a copy), and its pill turns solid blue when on. While turning, the arrows and handles turn with the items, past a
  quarter turn too. Thanks [@jmtscaff](https://github.com/jmtscaff) (#134).
- **The iPhone download is now `-iphone-ipad-arm64.ipa`:** it always ran on iPad too, as the full modeler (only
  ordinary iPhones are view-only). The website and docs say so now.

## 0.14.4-alpha
**Getting ready for smaller releases: every copy now updates from the files that stay.**
### Changed
- **Fewer downloads from 0.14.5 on:** one Mac disk image, an .msi each for Windows x64 and Arm64, and the AppImage,
  .deb and .rpm for Linux (plus Android and iPhone). Releases build faster, and the downloads list is shorter.
- **Portable Windows copies** now update from the .msi: ShapeCraft unpacks its files into your folder (nothing is
  installed, no administrator needed), so the copy stays portable.
- **Unpacked Linux folders** (the .tar.gz download) now update from the .deb's files, keeping the folder where it is.
- **A portable Windows copy or an unpacked Linux folder that skips 0.14.4** (it is the bridge) won't find its download
  in 0.14.5 and offers the download page instead. Updating once now is enough.
- The website's Windows download is the .msi now.

## 0.14.3-alpha
**Linux packages that install anywhere, and touch fixes.**
### Fixed
- **Linux .deb and .rpm:** they now ask for every library ShapeCraft uses (fontconfig, FreeType, X11, xz, zlib, zstd);
  on a minimal Debian or Ubuntu the programs didn't start. The .rpm installs on openSUSE too.
- **Updates on Arch:** a .deb converted into a pacman package went looking for the .rpm to update itself. pacman
  looks after that copy now. Thanks [@johanl19](https://github.com/johanl19) (#133).
- **A renamed sketch opened again** showed the name it was made with in Items and above the tools until it was
  closed. It keeps its name. Thanks [@johanl19](https://github.com/johanl19) (#110).
- **A tap on a project** (Recent or All Projects) on a Linux or Windows touch screen only picked it. It opens it now,
  as on a tablet. Thanks [@johanl19](https://github.com/johanl19) (#110).

## 0.14.2-alpha
**Print projects with many parts: objects made of colour parts, several plates, best orientation for everything.**
### New
- **Print objects:** an inlay or a colour part sitting in a bigger body prints as a part of it, as one object (one
  pose, one place on the plate), with each part keeping its own colour. Print as One Object and Print Its Parts
  Separately change that by hand.
- **Plates:** what one plate can't hold goes on the next, laid out side by side like a slicer does, each with its
  number. The Plates section lists every plate with its objects, colours, grams and time; plates can be added,
  renamed (double-click) and removed, and an object moved to any plate. A plate keeps to your printer's filament
  slots (Filament Slots in Limits) and leaves the back corner free for the prime tower when it prints in colours.
- **Best Orientation for Everything** lays every object down its best way at once. The model itself still doesn't
  turn.
- **More checks:** objects with a small footprint for their height (add a brim), plates with more colours than
  slots, and plates with no room left for the prime tower.
- **Export with Use Print Layout:** the 3MF keeps each object with its named, coloured parts and lists the plates.
- **Send to Bambu Studio** opens as a ready project on your Bambu Lab printer: its own printer, process and Bambu
  PLA Basic presets, every plate with its name, one filament per colour (painted faces included), each plate's prime
  tower in its corner and purge amounts worked out from the colours. Tested on the H2S, H2D, X2D, P1S and A1 mini.
- **Put objects where you want them:** drag an object across the plate (or onto another plate) and it stays there,
  inside the plate's edge, so you can keep clear of a worn spot on your bed. Everything else stays where it is; a
  blue outline shows where it lands, red when it would land on another object. Arrange All Plates Again lets
  everything go back to the automatic layout. Slicer exports keep your placement.
- **Objects on Top of Each Other** is flagged in Checks.
### Changed
- **Fits Between Parts** (was Tight Fits) names each pair of parts printed apart that are too snug to go together
  ("Back half · Wheel: overlap by 0.40 mm", "no gap at all"), explains what to leave, and lets you mark a fit you
  designed on purpose (a snap or press fit) as Meant, so it stops counting as something to check. Click a pair to
  select both.
- Checks on an object made of parts see it as one piece: a part resting in its pocket isn't counted as needing
  support, starting in mid-air or overlapping.
- Objects sit towards the middle of their plate instead of in its corners, clear of the prime tower.
- On beds smaller than 300 mm the prime tower's corner is right by the back corner, so big parts still fit beside it.
### Fixed
- Clicking an object in the Plates list (or in the view) took seconds on a big project: every pick threw away the
  checks and the layout and worked them out again. It's instant now.
- A part only just smaller than the bed (inside the bed but not its edge margin) was left off every plate; it now
  gets a plate of its own.
- When a plate has no room at all for a prime tower, the Bambu Studio project turns the tower off rather than
  printing it into a part.
- Send to Slicer put objects somewhere other than where the Print workspace showed them on any printer but a custom
  one (the export packed them onto a 256 mm bed), and sending a selection packed it again on its own. Every object now
  lands in the slicer exactly where it sits on the plate in ShapeCraft.

## 0.14.1-alpha
**More ways to draw circles and ellipses, a sketch Chamfer, and an Interface Size for touch screens.**
### New
- **Circle by 2 or 3 points:** click Circle again while it runs (or Sketch ▸ Circle) for 2 Points (the ends of a
  diameter) or 3 Points (anywhere on the rim), next to Center. Thanks @Fura123 (#129).
- **Ellipse by its box:** Ellipse ▸ Bounding Box draws it from two opposite corners. Thanks @Fura123 (#128).
- **Chamfer in a sketch:** next to Fillet in the sketch toolbar (and Sketch ▸ Chamfer Sketch). It cuts the picked
  corners (or all of them) with a straight line at the distance you drag or type, the sides staying on their lines.
  Thanks @Fura123 (#127).
- **Interface Size on touch screens:** Preferences ▸ User Interface has Interface Size (70 % to 125 %) and Same Size
  Upright and Sideways, so a tablet held sideways can show as much as it does upright. Thanks @richcourt (#130).

## 0.14.0-alpha
**A Print workspace: your parts on the printer's plate, checked before you slice.**
### New
- **Print** (next to Visualize in the toolbar, in the workspace switcher, the Tools menu and File ▸ Export to): the bodies laid on your
  printer's plate the way they'll print, with layer lines up close. Bambu Lab's whole lineup is there, the H2S
  first, plus popular Prusa, Creality, Elegoo, Qidi and Voron printers, or type your own size. The plate shows the
  printer's name and a 10 mm grid; both can be turned off. Your pick is remembered.
- **Checks painted on the model:** where it needs support (red), steep overhangs (amber), bridges (blue, magenta
  when longer than your limit), spots that start in mid-air, walls too thin and gaps too narrow to print, and parts
  that sit too close to each other (or overlap). Each has a count and a switch, and the limits (overhang angle,
  bridge length, wall, gap, layer height) can be changed.
- **Best orientation:** pick a body and the panel ranks the ways to lay it down by how much support each needs,
  how tall it stands and how much sits on the plate. Hover one to preview it, click to use it, or click Lay on Face
  and pick a flat face. The model itself doesn't turn: the pose goes to the slicer when you export.
- **Fixes for printing:** round holes on their side become teardrops (no sagging roof), the bottom edge gets a small
  chamfer against elephant's foot, and Make a Fit Test adds a bar of holes at several clearances with a matching
  peg, to find the fit your printer gives.
- **Spool colours:** the Print panel names the real filament nearest each colour you used and snaps the slightly-off
  ones to it; the colour picker has a Filament Colors grid (Bambu PLA Basic, PLA Matte and PETG HF).
- **Filament estimate:** grams, metres, cost and a rough print time for your material, price and infill.
- **Export Selection:** right-click a body (double-click selects the whole body) for Export Selection…, Quick
  Export Selection or Send Selection to Slicer, and the Export dialog has a Selection Only switch. No more hiding
  everything else to export one part. Also in the Items list's menu.
- **Pick your slicer in the Print panel:** the printer and the slicer sit together at the foot of the panel, right
  above Send to (your slicer). Bambu Studio, OrcaSlicer, PrusaSlicer, Cura and others show when installed, or
  your system's default app for 3MF files.
- **Move any face in any direction.** Drag a face along itself (an end face up or down, say) and the faces around it
  tilt or bend smoothly to stay attached, instead of "these faces can't be moved on their own".
### Changed
- **3MF keeps painted faces.** Faces coloured on their own go to the slicer with their colour, so Bambu Studio offers
  to match them to your filaments when the file opens.
- **STL, 3MF and Send to Slicer use the print orientation** once a body has one (Use Print Orientation in the Export
  dialog turns it off).
- Parasolid export can take just the selected bodies.
- **The Print workspace got a proper look:** sections fold like Visualization's, rows sit on cards, a banner says
  whether the model is ready to print or how many things to check, the estimate shows as three figures, and the plate
  is a clean charcoal sheet with its printable area marked (no axis lines across it).
- The printer is shown big at the top of the Print panel, and its list (like the slicer's and the filament's) pops
  over the panel instead of pushing everything down.
- **Space sketches on the picked face** even with the pointer moved away from it, and the camera glides there
  (when Animate Camera is on in the view menu).
- **The workspace switcher slides in** with the title moving over and the rest dimming, instead of appearing at once.
- **Window corners on macOS 26** round like the sidebars inside them, with the classic window buttons.
### Fixed
- A shape joined flush with a body's top (its outline snapped to the body's edges) no longer leaves a line across
  the top, so the whole top face picks and moves as one.

## 0.13.34-alpha
**Sketch fillets take a typed radius and change together; offsets go inward; older sketches open on the model as it is.**
### Changed
- **An older sketch opens with the model as it stands.** Clicking the curves of a sketch made before later steps
  (a move, say) no longer puts bodies back where they were when it was drawn: a moved part stays where you moved
  it, so you can draw around it, and a body made from the sketch follows your edits while it's open. Thanks
  [@hamzty](https://github.com/hamzty) (#108).
- **The fillets of one Fillet change together.** Type a new radius on any of them and all of them follow; the sides
  stay straight and the outline keeps its size.
### Fixed
- **Fillet in a sketch takes a typed radius** while it runs: type a number, or click the "R" value beside the
  arrow.
- **Changing a sketch fillet's radius afterwards no longer tilts the sides** it rounds.
- **Offset Edge goes inward with a negative distance** on any closed outline, a filleted one too (it could go
  outward either way). Thanks [@Fura123](https://github.com/Fura123) (#125).

## 0.13.33-alpha
**Tangent arcs and circles keep their sizes; History shows each step through the model.**
### Changed
- **Hovering a History step shows the model see-through,** its hidden edges drawn, with what the step made in
  green. A step that added to a body (a block extruded onto it) colors only what it added. Thanks
  [@jon-daemon](https://github.com/jon-daemon) (#118).
### Fixed
- **An arc made tangent to a circle ends where it touches it,** and its ends stay there when its radius changes.
- **A picked arc's radius can be typed:** click the "R" value beside it.
- **A circle tangent to other circles keeps the diameter you type** instead of jumping to another size. Thanks
  [@Fura123](https://github.com/Fura123) (#124).

## 0.13.32-alpha
**History steps opened on the canvas behave again.**
### Fixed
- **A pulled Extrude step shows its new size.** With an Extrude step opened from History, the body now changes when
  you let go of the arrow (or change the distance in its card), instead of staying as it was until you closed it.
- **Fillet, Chamfer and Shell steps open with their arrows** in a project you just opened, and after cancelling an
  edit of another step. Thanks [@jon-daemon](https://github.com/jon-daemon) (#115).

## 0.13.31-alpha
**Shell works on bodies with small fillets, and new projects start in the units you last picked.**
### Changed
- **New projects start in the units you last picked** (Millimeter, Centimeter, Meter, Inch or Foot, from the
  units button under the snapping magnet), and an empty project opens on a grid of one of those units (1 in, 1 ft).
  Thanks [@Pinstriper](https://github.com/Pinstriper) (#123).
### Fixed
- **Shell no longer fails when the wall is thicker than the body's fillets** ("The walls don't fit at this
  thickness."). Inside, those roundings become sharp corners, and the outside keeps them. Closed hollows (every face
  picked) work the same way. Thanks [@Pinstriper](https://github.com/Pinstriper) (#122).

## 0.13.29-alpha
**Fixes a freeze in Preferences.**
### Fixed
- **Preferences no longer freezes the app** when you click a page in its sidebar.

## 0.13.28-alpha
**Preferences redone as a sidebar of grouped pages with search, see-through bodies in Visualization, a taller title bar
you can drag from anywhere, and Visualization's panel sliding in again.**
### New
- **Opacity in Visualization.** Double-click a body to pick the whole of it (handy when it has many faces); the
  colour picker then has an opacity bar and a percentage under the hue. The opacity carries over into modeling, and
  see-through bodies stack in depth order, so several in a row layer up cleanly with their edges still crisp.
- **Search in Preferences**: type to find a setting; matching pages stay in the list.
### Changed
- **Preferences** is laid out as a list of pages on the left (Application, Files & Sync, Add-ons, ShapeCraft) with
  coloured icons, and settings in grouped cards on the right. On High rendering quality the window is frosted glass.
  It moves when you drag it, and still grows into view.
- **Text** is drawn at the system font's text optical size, so labels come out a little wider and easier to read
  everywhere, Preferences most of all.
- **Title bar (macOS)**: taller, with the window buttons in its middle, and the whole bar drags the window.
- **Visualization**: a picked body is outlined instead of filled, so its own colour and material show; with
  something picked the tool column offers Deselect All; the Roughness and Opacity rows show only for materials that
  use them.
### Fixed
- **Entering and leaving Visualization** animates again: History slides out to the right and Visualization's panel
  slides in once it has made way (and back).
- **Preferences couldn't be moved** any more.

## 0.13.27-alpha
**Scale a single face into a taper, Visualization's panel laid out properly with new materials and environments,
curvature combs you can tune, and many icons redrawn.**
### New
- **Scale a face (#121).** Pick one flat face and Scale it: the face grows or shrinks in place and the walls beside
  it follow, so a cylinder's top becomes a funnel or cone and a box's top a frustum. Uniform or along one axis, with
  its own History step. The face as it was stays light blue under the preview.
- **Environments**: Bright Salon 1, Bright Salon 2, Dark Salon and Minimalistic. Projects saved before keep their
  own panoramas and backdrop colours.
- **Two PLA materials** in Plastic: Colored PLA - Side and Colored PLA - Top/Bottom Layer, tagged New. Long material
  names wrap onto a second line.
- **Display Modes ▸ Show Curvature Combs ▸ Scale and Density**: longer or shorter teeth, closer together or further
  apart.
- **Visualization ▸ Exit Visualization** under Search takes you back to modeling.
- **Transform ▸ Pattern** opens Pattern - Linear and Pattern - Circular.
### Changed
- **Visualization's panel**: a little wider, its tabs, search field, Used Materials row and material tiles sized and
  spaced like the rest of the app; environment cards taller; the Camera tab's sliders have a bigger knob, a thicker
  track and a wider value box, with rules between their groups.
- **Icons**: the sketch's Project, Fillet, Scale, Pattern - Circular and Rotate Around Axis have their own outline
  icons; every plane and axis in Construct has its own; Chamfer and Tools ▸ Primitives have their own; Fillet, both
  Patterns, Translate, Extrude, Sweep, Wrap & Emboss, Offset Face and Insert ▸ Project are redrawn. A running tool's
  icon on its white button keeps its cut-outs.
- **Section View, waiting for its plane**: bodies turn see-through so the origin's planes show inside, and faces
  don't light up under the pointer.
- **Plane - Midplane**: bodies turn see-through while it runs, and the new plane shows through them in green until
  you press Done.
- **Picked rows in Items** are blue while you're working in the list, and grey when you picked in the view.
- **Insert ▸ Create Variable** (was Variable). The "new" dot sits on Primitives.
- **History's column** is 2 pt wider.
- **Fillet seen end-on**: the value sits past the handle's arrow instead of over it.
### Fixed
- **A click between a tool's icon and its label** picks it (it used to close the menu).

## 0.13.24-alpha
**Primitives with an arrow for every size, a Result badge and face snapping; curvature combs; Fractional inches and
grids that step in round inches or feet; and menus, popovers and panels closer to how they should look.**
### New
- **Primitives: an arrow for every size.** A box shows its length and width arrows as well as its height; a cylinder,
  cone or sphere its diameter across the view (a cone its top too). Pull an arrow, or click it and type; the size
  typing changes has a blue-edged value.
- **Primitives: Result.** A primitive placed where it meets a body shows a Result badge after the size you're
  changing: New Body, Union, Intersect or Subtract.
- **Primitives snap to a face**: while one waits to be placed, the face under the pointer fills purple with its
  corners and edge middles marked; click near one to put the primitive exactly there.
- **Tools ▸ Primitives** opens Box, Sphere, Cone and Cylinder, and the running tool shows that shape's name and icon.
- **Display Modes ▸ Curve Analysis ▸ Show Curvature Combs**: every curved sketch curve shown gets a comb, its teeth
  as long as the curve bends, with a red line along their tips.
- **Fractional inches**: in inches, Units ▸ Foot & Inch Format ▸ Fractional shows lengths to the nearest sixteenth
  (16 1/2 in).
- **View ▸ Appearance ▸ Show Pinned Measurements.**
- **The Items ⋯ menu** adds New Folder, Show Hidden Sketches, Invert Sketch Visibility, Collapse All Folders and
  Expand All Folders, in groups.
- **History has a footer** with a New Group button for the steps you ⌘-clicked.
### Changed
- **A primitive goes on an item or the origin**; a click on nothing ends the tool. Its hint shows the shape being placed. While it's being placed it is drawn
  plain grey, isn't listed in Items until it's applied, and its card opens only when you ask for it (or with Show on
  Tool Start).
- **The grid in inches or feet** steps in round numbers of that unit (0.05 in, 0.005 ft), not in converted
  millimetres.
- **The Units popover** shows Foot & Inch Format only in inches or feet, before Degree Format.
- **The Snapping popover** has bold titles, a picture before each switch and a rule under each row.
- **The right column's popovers** sit closer to their button with a rounded arrow, their switches a deeper blue, and
  the column's labels hide while one is open.
- **The View popover**: Views / Appearance sits at the top, and the field-of-view slider has more room.
- **Right-clicking an item in Items** offers New Folder with Item, Show/Hide, Isolate and Rename, then Delete, Zoom to
  and New Drawing..., in groups.
- **A primitive's or a sketch's History step** no longer offers Duplicate or Zoom To in its menu.
- **History's Related to Selection bar** is a little softer.
- **The project switcher** runs up over the title bar, with taller rows and larger icons.
- **The Screenshot sheet** is centred on the window.
- **The Items filter menu** opens to the right of its button; **the Items footer** sits a little lower, with a clearer
  New Folder icon.
- **A column cut to fit the window** starts a little lower under the line below Items.
- **Card pull-downs** (Continuity, Overflow…) are as wide as their text.
- **CLI:** axis_along_edge, plane_through_edge and plane_on_curve list their sketch-curve form in their help.

## 0.13.20-alpha
**Drag History steps into a new order or into a group, Measure on sketch curves, a Two-Sided extrude in ShapeCraft
Extras, curves that stay picked when you leave a sketch, clearer Move, Extrude and Fillet handles, and a fix for To
Object on faces with a sketch.**
### New
- **Drag a History step to move it.** A blue line shows where it lands; drop it on a group's row to put it in that
  group as its last step. The model is rebuilt in the new order (one undo step); a step that now comes before what it
  needs is marked as failing. (jon-daemon, #118)
- **Measure a sketch curve**: its Length, and a circle's Diameter.
- **Extrude: Two-Sided** pulls each side its own distance, with an arrow per side and a Distance 2 row in the card.
  It's one of the new **ShapeCraft Extras** (Preferences ▸ ShapeCraft), tool options a .shapr file can't hold;
  they're off by default. (jon-daemon, #115)
- **Preferences ▸ Tutorials ▸ Show every tool in the column**: the lessons show the whole left column, not just the
  tools the step needs. (#48)
- **Click a History group's name** to pick the group; its chevron opens and closes it.
### Changed
- **Measure's rows** read Angle, Parallel distance or Min distance, Central distance, Max distance, then Sum Surface
  Area or Sum Length (and Diameter for one circle), each with what was picked ("2 faces"); values show up to four
  decimals.
- **Clicks in Measure stay in Measure**: a sketch's curve or point no longer opens the sketch, and no tool is offered.
- **The value field** you type a number into is a see-through grey.
- **Extrude's handle row**: from the arrow outward, Result, then Sides, then the value, on a thin line with a tip at
  each end. The draft handle shows once the card gives the walls a Draft Angle.
- **A cut being pulled** shows its opening outlined, no longer covered in orange.
- **A picked profile keeps its tools** in the left column, Extrude lit, while Extrude's card is open; Result reads
  New Body until the profile is pulled.
- **The sidebar you last clicked in** has a blue rim.
- **Curves picked when you leave a sketch stay picked**, with their own tools in the column and Move/Rotate ready;
  a tool that works inside the sketch opens it first.
- **A picked circle** shows its diameter after its length at the bottom.
- **Bodies that don't touch** no longer offer Union, Subtract or Intersect. (#92)
- **Two flat faces** offer Loft.
- **A closed History group** shows a warning when a step inside it fails.
- **In Items, an item partly picked** (a face or edge of a body) gets a dim blue-grey row.
- **A body picked in Items** keeps its tools in the column, Move/Rotate lit.
- **Turning with Move/Rotate** traces the turn so far as a solid arc on the ring.
- **While a Move/Rotate handle is held** the bodies show plain grey, and a plane handle shows no value.
- **Pulling a face out** with Offset Face (or Extrude on a face) shows the part as it was inside the see-through
  result.
- **A sketch line picked outside its sketch** offers Axis - Along Edge, Plane - Through Edge and Plane - On Curve at
  Point, and all three now work on sketch curves.
- **What you draw in a sketch isn't left picked.** It keeps its dimension; Escape ends the tool and the next Escape
  leaves the sketch.
- **Sketch dimensions** show the unit smaller, after the number; in a sketch the length at the bottom reads grey.
- **Fillet** shows a dashed lead from the edge to its handle, which runs square to the edge. One picked edge no
  longer offers Split Body.
### Fixed
- **Extrude To Object**: a face with a sketch on it can be picked as the object. (jon-daemon, #115)

## 0.13.17-alpha
**Primitives (Box, Sphere, Cone, Cylinder), History groups, an Accent Color, Edit ▸ Cut, Thread for 3D printing or machining, option
cards for Union, Subtract, Intersect and Move, sketch constraints that keep joined corners and put a tangent line's end
where it touches, a tighter History list, plain tool labels, and new Preferences for a
Figma-style hand, arrow-key nudges and ⌘⌫ on History steps.**
### New
- **Group several History steps at once.** ⌘-click or ⇧-click steps to pick them, then right-click ▸ New Group with
  Selection.
- **Preferences ▸ User Interface ▸ Accent Color** (Blue, Purple, Pink, Red, Orange, Yellow, Green, Graphite) and labels
  Only for Hovered Buttons.
- **Preferences ▸ Graphics ▸ Tessellation Very High** for the smoothest curved faces.
- **Single Key Action ▸ Command Search**: typing a letter on the canvas opens Search with it. **Start ShapeCraft with ▸
  Projects** opens the Projects list instead of Recents.
- **Tools ▸ Primitives: Box, Sphere, Cone and Cylinder** without a sketch. Click a face (the shape stands on it), the
  grid or near the origin (it snaps there); pull its arrow for the height (a sphere's sets its diameter), or set the
  sizes and Result (New Body, Union, Subtract, Intersect) in its card, or type the height. Its History step opens the
  same card later.
- **History groups.** Right-click a step ▸ New Group with Selection. Click the group's row to open or close it, double-
  click (or right-click ▸ Rename) to rename it; Ungroup lets its steps go, Delete takes them with it.
- **Edit ▸ Cut (⌘X)** for bodies; Paste brings them back where they were.
- **Thread: Manufacturing.** 3D Printing offers ISO, ANSI, ACME and 90° profiles (mm and inch sizes) that print without
  supports, with Extra Clearance; Machining offers the standard profiles with a tolerance Class (6g, 4h, 8g, 6H,
  2A, 2B...).
- **Union, Subtract, Intersect, Move/Rotate, Mirror, Translate and Pattern - Circular open a card** from their ≡:
  the bodies taking part (each with its ×) and their switches, such as Keep Modified Bodies and Keep Subtracted
  Bodies for Subtract.
- **Figma navigation preset.** Hold Space and drag with the left button to pan; a Space tap still starts a sketch. The
  middle button pans, the right one turns the view. (jan-tdy, #31)
- **Arrow keys nudge in Move/Rotate** (Preferences ▸ General ▸ Move/Rotate, off by default): 1 mm along the gizmo arrow
  that points the key's way on screen, or 1° when a turning arc is in use; hold ⇧ for 10. (jan-tdy, #51)
- **⌘⌫ (Ctrl+Backspace) deletes the History step you've opened** (Preferences ▸ General ▸ History, off by default).
  (jon-daemon, #118)
### Changed
- **Preferences are grouped** as General, User Interface, Input, Graphics, Import, then ShapeCraft, Tablet,
  Plugins, Sync and Advanced.
- **The History filter's bar sits above the list's rule**, hidden steps show as (n) on a dotted line, and the
  breakpoint stays in view while a filter is on.
- **Bodies that don't overlap**: the column leaves out Subtract and Intersect.
- **A tighter History list**: closer rows without lines between them, a slim bar that always ends
  the list (drag it up to roll the model back), a plain hover with no ⋯, and an empty History that shows only that bar.
  A step's right-click menu now starts with Move Breakpoint Here.
- **Tool and sidebar labels are plain text**, with a plate only behind the one under the pointer; panels are a shade
  lighter.
- **Show on Tool Start** opens Chamfer's and Split Body's cards too. (jon-daemon, #116)
### Fixed
- **On a short screen (a 1280×800 tablet) the Tools list ran off the bottom**, so Thread and Primitives couldn't
  be reached. A list too tall for the screen now goes on in a second column, and the column's own labels stay hidden
  behind it.
- **Extrude ▸ To Object** showed Union as Result's Auto while it cut when the face picked was behind the
  profile. Auto now shows what it will do. (jon-daemon, #115)
- **Horizontal or Vertical on a line whose ends are joined** moved its ends off the lines beside it. Joined corners now
  stay joined under every constraint. (jon-daemon, #114)
- **A line made tangent to a circle** touched the circle somewhere along its length and kept its old ends, so its length
  came out wrong. Its end is now the touching point, and it stays there when the circle changes.
  (DavidBHV63, #120)
- **The Move gizmo seen straight down an axis** (Top, Front, Right) drew the turning arcs edge-on over the arrows. Those
  arcs and plane tabs now hide when they face you edge-on. (jan-tdy, #51)

## 0.13.14-alpha
**A Screenshot window with a live preview, History steps that open on the canvas (Extrude, Fillet, Chamfer, Shell),
Align to world planes and axes, decals that turn and scale by hand, OBJ colours from .mtl, Fillet and Chamfer that grow
by ⇧-click, Coincident and Midpoint on points, and a Section View that looks the part.**
### New
- **Add edges to a fillet or chamfer while you pull it.** ⇧-click another edge of the body and it joins the same step
  (⇧-click one of its edges to take it out); the arrow moves to the edge you added. The picked edges stay drawn blue
  where they were. (jon-daemon)
- **A Chamfer card.** Pick Chamfer again while it runs (or turn on Show on Tool Start) for Edge, Type (Equal Distance or
  Two-Distance), Distance or Distance #1 and #2. (jon-daemon)
- **Coincident and Midpoint take points.** Pick two sketch points, or a point and a line, circle or arc: Coincident
  (⇧N) puts them together or the point on the line or curve; Midpoint (⇧M) puts the point at the line's middle.
  (jon-daemon)
- **Plane and axis points snap to real points.** Plane Through 3 Points, Axis Through 2 Points and the "at Point" planes
  take a body corner, an edge's middle, a round edge's center or a sketch point when the pointer is near one, marked
  with a ringed dot. (jon-daemon)
- **Steps opened from History come up on the canvas**: an Extrude's arrow on its profile, a Fillet's or Chamfer's on its
  edges, a Shell's on its walls, as when you made them. Pull or type to change the step, Done keeps it, Cancel (or
  Escape) takes it back. (jon-daemon)
- **Screenshot is a window**: the picture as it will be saved, with how the bodies are drawn, grid, see-through
  background, edges and size in its header, and Generative Render, Copy and Save beside Done.
- **Align to the world**: once a face is picked to align, the XY, XZ and YZ planes are targets too; an edge can go onto
  the X, Y or Z axis. Round edges align by their centre and axis (a hole onto a peg).
- **Decals turn and scale on the canvas**: drag the knob above a picked decal to turn it, the square at its corner to
  size it.
- **OBJ import takes colours from the .mtl file** beside it (each material's diffuse colour).
- **A Chamfer step's card** has Type, Distance (or Distance #1 and #2) like the running tool's.
- **Show on Tool Start** opens Shell's card too.
- **Backspace suppresses the History step you've opened.**
- **One chip per edge or profile** on a step's card, each with its own × to take that one out. (jon-daemon)
- **Extrude's card shows To Object**: what it reaches, Select... or Edit... to pick another, × to let it go. (jon-daemon)
- **Tips while a file imports.**
### Changed
- **Pull an edge's arrow away from the body to round it, push it in to bevel it**, the other way round from before.
  Once made, the step stays a fillet or a chamfer.
- **Hovering a History step that took material away** (a fillet, a chamfer, a cut) tints only the faces it made, and
  shows what it took as a dark ghost; other steps' results are tinted a clearer green. (jon-daemon)
- **Section View's handles**: a short blue arrow with its value along it, the flip button beyond, and two small double
  arrows that tilt the cut; "Section View ON" stands over the view while you edit it.
- **The bar under the view** is plain words and values over the view; two faces at a right angle read "◺ 90°" and
  touching picks no longer list a 0 mm distance.
- **Offset Face on a whole body** puts its arrow on the face turned towards you.
### Fixed
- **Construct ▸ Plane ▸ Midplane with nothing picked** waits for two faces or planes instead of starting Extrude on the
  first face. (jon-daemon)
- **Tab while dragging a selection box** changes its filter instead of moving the keyboard to a search field.
  (jon-daemon)
- **Extrude ▸ Through All** draws its preview all the way through the model, not at the old distance. (jon-daemon)
- **A negative draft angle** (walls leaning out) keeps the corners sharp instead of rounding them. (jon-daemon)
- **A see-through Screenshot** in Modeling came out with the view's background; it's see-through again.

## 0.13.11-alpha
**Search and filters in Items and History, Recently Deleted, quick measurements, trim by dragging, Find Open Ends, Shell
corner types, named saved views, and a clean Quit on newer macOS.**
### New
- **Quick measurements.** With two faces or edges picked, the bar under the view also shows the shortest distance between
  them and its X, Y and Z parts. Hover any value there to see its label in the view; click it to pin it.
- **Extend reaches further.** It also stops where another line or arc would go on if it were longer, at the sketch's X
  and Y axes, and at a line further along the same line (the two stay separate).
- **SVG import reads `<use>` and `<text>`.** Shapes, groups and symbols placed with `<use>` come in wherever they're used,
  and text comes in as sketch text in its font and size.
- **A dimension's own precision.** Double-click a dimension on a drawing: its card now has Precision, which overrides
  the drawing's for that dimension alone.
- **Notes on drawings move and change.** Drag a picked note to move it; double-click it to change its words.
- **Recently Deleted.** Deleted projects and folders now show under Recently Deleted in the home screen's sidebar, each
  saying how many days it has left. Right-click ▸ Restore puts it back; after 30 days it goes for good.
- **History filters.** The filter button beside Search Steps narrows History to the steps that use variables, the steps
  that made the isolated items, or the steps behind what's selected (which also comes on by itself when you pick
  something). The filter shows as a bar with Clear, and when nothing matches, a Clear Filter button.
- **Hovering a History step shows what it made**: its shape as that step left it, tinted green and seen through the rest
  of the model.
- **Preferences ▸ Menu Icon Size**: Small draws the side columns' buttons smaller, so more tools fit.
- **Preferences ▸ Show Menu Button Labels ▸ On Hover, On All Buttons**: the labels stay hidden until the pointer is over a
  column, then all of that column's labels show.
- **Generative Render in Screenshot mode**, under Capture.
- **Search Items and Search Steps.** A search field heads the Items list and the History list; type part of a name and
  only what matches stays listed (Items lists matches out of their folders). The Items filter is now the round button
  beside it. Escape in the field empties it.
- **Trim by dragging.** With Trim running, drag across curves and every piece the pointer crosses is cut away, in one
  undo step. A click still trims one piece.
- **Find Open Ends.** Right-click a curve of the open sketch ▸ Find Open Ends marks every end that touches nothing with a
  red dot, so you can see why a profile won't close.
- **Horizontal/Vertical on two points.** Pick two sketch points (no lines) and Horizontal/Vertical (⇧V) lines them up:
  level when they sit side by side, one above the other when they're stacked. The first point stays put.
- **Shell ▸ Corner Type: Sharp or Round.** Sharp (the default) lets the walls meet at a point at inside corners; Round
  keeps the wall the same thickness all the way round them. On the Shell card (≡ beside Shell while it runs) and when
  editing the step in History.
- **Named saved views.** Saving a view goes straight on to naming it, and a saved view's right-click offers Rename,
  Update and Delete. Saved Views lists your views plus one empty slot for the next, and checks the one you're at.
- **Item ▸ Show Hidden Sketches and Invert Sketch Visibility**, beside the pair for bodies.
- **The arrow keys walk the Items list** once you've clicked a row: ↑/↓ go to the row above or below and pick it, → opens a
  folder and ← closes it (or goes up to its folder), Return or F2 renames the row.
### Changed
- **Plane - Midplane waits for Done.** The plane is made at once and shown, its button lit; Done keeps it and Cancel
  takes it back.
- **Move reads along the arrow.** Pulling a Move arrow out shows a positive distance whichever way its axis runs, and a
  typed distance goes the way the arrow points.
- **Extrude's dashed line ends in an arrow tip** by the handle.
- **Placing a Section View doesn't light up what's under the pointer.**
- **Return on the home screen renames the picked project**, as in a Finder window; double-click, ⌘↓ or ⌘O opens it.
- **A control spline's polygon hides while Trim or Extend runs**, so only the curves you can cut show.
- **A History step's right-click opens its menu**, and with a breakpoint already in the list its first entry is Move
  Breakpoint Here.
- **Shell's walls meet sharp at inside corners unless you pick Round.** Before, they were always rounded there, which
  could fail on some parts (a block with a cylinder on it, opened at the side).
- **A slot's radius follows the pointer's distance from the nearest arc center** while you draw it, so pulling past an
  end works too; beside the slot it's the same as before.
### Fixed
- **Quitting on a Mac no longer leaves a crash report.** On newer macOS, ⌘Q saved everything and closed, then showed
  "ShapeCraft quit unexpectedly". Thanks [@medeirosblanco-bot](https://github.com/medeirosblanco-bot) (#113).
- **.shapr files with History groups open right.** Steps inside a group were skipped, so a body a grouped step had used
  up (the tool body of a Union) came back as an extra body.
- **A radius can't be set on a straight line** (scripts and the command line could, and the sketch then misbehaved).

## 0.13.7-alpha
**Sketch points drag, a face's edges close sketch profiles, folders from a selection, and the Mac starts again after an
early quit.**
### New
- **Sketch points drag with no tool running.** Grab a line's or arc's end and it moves, with whatever meets it there
  following; a circle's, arc's, ellipse's or polygon's centre carries the whole curve. The point snaps to the rest of the
  sketch as you drag. Thanks [@jon-daemon](https://github.com/jon-daemon) (#107) and
  [@johanl19](https://github.com/johanl19) (#110).
- **A face's edges close sketch profiles.** In a sketch started on a flat face, lines drawn from edge to edge split the
  face into regions you can extrude, without projecting the edges first. Thanks
  [@jon-daemon](https://github.com/jon-daemon) (#107).
- **Item ▸ New Folder with Selection (⌘G / Ctrl+G)** puts the picked rows into a new folder, also from a row's menu, and
  dragging one of several picked rows moves them all. Thanks [@stranius](https://github.com/stranius) (#109).
- **Preferences ▸ General ▸ Lines and Points ▸ Draw thicker** draws sketch curves, body edges and points heavier. Off by
  default. Thanks [@jon-daemon](https://github.com/jon-daemon) (#107).
### Changed
- **Offset Edge in a sketch shows Cancel, and Done once pulled,** at the bottom of the view, so a pen or a finger can
  finish it without Return. Thanks [@johanl19](https://github.com/johanl19) (#110).
- **The tablet link offers name.local first**, then the address, then the bare computer name, so the QR code works on
  networks whose router doesn't know the computer's name. Thanks [@johanl19](https://github.com/johanl19) (#110).
### Fixed
- **ShapeCraft starts again on a Mac that was quit within seconds of opening it** (from the Dock, a log out or an update).
  Such a quit made the next start skip Metal, and every start after failed with "Failed to create surface". A graphics
  path skipped after a crash now gets the last try instead of none. Thanks
  [@medeirosblanco-bot](https://github.com/medeirosblanco-bot) (#111).
- **A sketch whose face goes away after an edit earlier in History stays where it was** and opens again, instead of
  failing with "isn't in the model". Thanks [@johanl19](https://github.com/johanl19) (#112).
- **Picking a tool with a pen no longer shows a snap point where the pointer was last**; the point appears once the pen
  moves or touches down. Thanks [@johanl19](https://github.com/johanl19) (#110).

## 0.13.6-alpha
**.shapr files go back and forth: no more crash on the other side, sketches keep their ellipses, letters and
constraints, and plain extrudes and fillets stay editable.**
### New
- **Extrudes and their fillets stay editable in .shapr files.** A body made by one extrude of a sketch profile (with holes,
  a draft or both sides), and then one fillet, now goes out as an Extrude (and a Fillet) of its sketch instead of a fixed
  imported body, so its distance and radius can still be changed on the other side, and History lists Sketch 01,
  Extrude 01 … in the order you made them.
- **Sketch constraints and dimensions cross over both ways**: horizontal, vertical, parallel, perpendicular, equal,
  tangent, coincident, midpoint, symmetric, lengths, distances, radii and angles. Ones coming in are kept only when they
  already hold, so nothing in a sketch moves.
- **Construction planes and axes, pictures (Insert ▸ Image, with their see-through and hidden state) and empty folders**
  go out in .shapr files and come back in.
### Fixed
- **A .shapr file with a construction line in a sketch (a Slot's centre line, say) no longer crashes the app it is opened
  in.**
- **Ellipses, letters and control-point splines made in the other app are no longer lost** when its .shapr file opens
  here; ellipses come in as ellipses.
- **Text in .shapr exports keeps every letter**, as exact outlines, instead of stopping after 20,000 short lines.
- **Parasolid export writes one file** with every body (text for .x_t, binary for .x_b) instead of one .x_b per body.
- **Ellipses in DXF exports open in other apps** instead of turning into a dot at the origin.
- **OBJ files come in at their real size and one body per group**, with their colours: files written in metres no longer
  come in a thousand times too small.
- **STL files with several separate pieces come in as one mesh body per piece.**

## 0.13.5-alpha
**Imported meshes and pictures move, sketches snap onto their own curves and mirror across the origin axes, and ShapeCraft
shows its icon on Windows.**
### New
- **Points snap onto a sketch curve anywhere along it**, not only at its ends and middle: near a line, circle, arc or
  spline the point lands on the curve itself, the purple mark shows where and the curve turns orange. Thanks
  [@richcourt](https://github.com/richcourt) (#102).
- **Sketch Mirror takes an origin axis as the mirror line.** Hover the red, green or blue axis while mirroring sketch
  curves: it lights up and the mirrored copy shows; click to mirror across it. Thanks
  [@micide0606](https://github.com/micide0606) (#104).
### Fixed
- **Imported STL, OBJ and 3MF bodies move and turn.** Picking one now brings up the Move/Rotate gizmo instead of asking
  you to pick something. Pictures from Insert ▸ Image move, turn and copy the same way. Thanks
  [@hamzty](https://github.com/hamzty) (#105).
- **Editing an extrude's draft angle no longer fails** with "NCollection_Sequence::Value" when its profile has a loose
  sketch line lying inside it. Thanks [@richcourt](https://github.com/richcourt) (#103).
- **The origin axes stay put while you move around** instead of flickering out on some graphics cards. Thanks
  [@micide0606](https://github.com/micide0606) (#104).
- **ShapeCraft shows its own icon on Windows**: in the Start menu, the taskbar, Explorer and the program's Properties,
  instead of the blank program icon. Thanks [@molumen](https://github.com/molumen) (#106).

## 0.13.4-alpha
**ShapeCraft gets past a graphics driver that crashes it, iPads on iOS 15 and 16 can run it, and Windows updates stay in the
folder you chose.**
### Changed
- **The iOS app runs on iOS and iPadOS 15.0 or newer**, down from 17.0, so older iPads that can't update any further still
  open it instead of closing at once (#100).
### Fixed
- **Windows updates install where ShapeCraft already is**, instead of moving it to the default folder under AppData every
  time. A copy installed for everyone stays installed for everyone, instead of gaining a second copy for just you. Running
  a newer .msi by hand also goes into the folder of the copy it replaces (#101).
- **A graphics driver that crashes ShapeCraft while it starts no longer stops it for good.** If the app closes on its own
  while starting on one way of drawing (Vulkan, say), the next start skips it and uses the next one (DirectX 12, OpenGL or
  the processor), says so, and Preferences ▸ ShapeCraft lets you try it again. Seen in Windows Sandbox with Intel's Vulkan
  driver; thanks DavidB63 for the reports.
- **The log says which graphics path and driver ShapeCraft started on**, and an unknown `--graphics` value is noted
  instead of passing silently.

## 0.13.1-alpha
**Sweep and Section View look and act as they should.**
### Fixed
- **Sweep refuses a path that runs along the profile's own plane** and says why in the banner, instead of making a flat body.
  Done waits until the picks make something, in Loft and Fill too.
- **Sweep's path shows in the selection blue**, its Result badge sits on the profile, and once the path is picked the left
  column goes back to the main tools.
- **Section View fills cut faces brick red with fine stripes**, and the face it was started from stays a face instead of being
  half cut.

## 0.13.0-alpha
**Loft follows guides, Fill spans curves, Sweep runs along edges, and the view can turn freely.**
### New
- **Loft has guide curves**, Tangent and Curvature ends with a strength each, and Periodic Loft, which closes a row of profiles
  into a ring.
- **Fill spans sketch profiles and guide curves**, not only a loop of edges. Each edge has a badge for how the new face meets its
  neighbor: G0, G1 or G2, or Set All at once.
- **Sweep runs along body edges and several sketches.** Profile Position says where the profile sits on the path: Auto, Path
  Intersection, Closest Point or Closest Endpoint.
- **Extrude ▸ To Object and Replace Face meet curved faces.** To Object also takes a whole body or a tilted plane, and the
  arrow can be pulled to a curved face.
- **A step's card picks its inputs again**: profiles, path, guides, faces, planes and targets, each with its own row. Click to
  add or remove, then Done.
- **A picked plane has its tools**: Scale, Project as Sketch, Axis - Perp. to Face, Text, Rotate Around Axis and Mirror.
- **Free Orbit**: Preferences ▸ General ▸ Orbit ▸ Turn freely in every direction turns the view about the screen, past
  straight up and down. Off unless you want it. Thanks [@jon-daemon](https://github.com/jon-daemon) (#99).
- **Section View outlines and fills what it cuts**, and its offset can be typed. Wireframe draws the outlines of round faces.
- **Materials**: Glass and glowing ones, with Opacity, Transmission, IOR, Emission and Roughness sliders and texture rotation;
  Pick Face Color; Reset to Default Material; materials read from GLB files and kept in GLB and USDZ exports.
- **Export**: Include Vertex Colors (OBJ, GLB), Include Mesh Bodies, and Save Each Sketch Plane Separately (DXF, DWG).
- **Import Planar Curves as Sketches**: loose curves in a STEP file come in as sketches (Import Preferences ▸ Custom).
### Changed
- **After Done nothing stays picked** in Loft, Sweep and Fill, and a click on nothing finishes them. Why a set of picks makes
  nothing is said in a red bar on the card.
- Plane and axis steps are named as their tools are ("Plane - 3 Points").
### Fixed
- **Ellipses, control-point splines and text are kept in `.shapr` exports.**

## 0.12.12-alpha
**Big models turn smoothly on slow computers, pens and touch screens work on Linux, moved bodies in `.shapr` files are where they
belong, and other languages fit.** Much of this comes from BAR × SUK's careful test of the Android app in Russian. Thank you!
### New
- **Big models draw coarser while the view moves**, and whole again the moment it stops. It only goes as far as your computer
  needs to keep up, so on a fast one nothing changes: a 1.9-million-triangle model turned at 30 frames a second on a 2016
  laptop and now turns at 58. Preferences ▸ General ▸ Coarser While Moving: Automatic, Always or Never (#25).
- **Pens on Linux** (Wayland): a pen hovers, picks and draws, its button is a right-click, and it never turns the view.
  Thanks [@johanl19](https://github.com/johanl19) (#97).
- **Touch screens on Linux** (Wayland): one finger turns the view, two pan and pinch; a tap picks and holding opens the
  right-click menu until a pen is used, which then does the picking. With no keyboard in use, sizes are tapped in on the
  numpad. Thanks [@johanl19](https://github.com/johanl19) (#97).
- **KDE's global menu** shows ShapeCraft's menus (Plasma on Wayland), and the window leaves its own row out while it does.
  Thanks [@johanl19](https://github.com/johanl19) (#97).
- **A fillet or chamfer can stop at the biggest size the part can take** while you pull it, instead of going sharp again:
  Preferences ▸ General ▸ Fillet and Chamfer. A cylinder's end pulled all the way is then a dome.
- **Colors change on the model as you drag** in Visualization, for bodies, faces and the backdrop. The whole drag is one undo.
- **Preferences on the projects screen of a tablet**, at the bottom of the sidebar.
- **A pen without a button can open the right-click menu**: Preferences ▸ Tablet ▸ Hold still, then lift.
### Changed
- **No window buttons on a maximized window** where KDE takes the borders off maximized windows. Thanks
  [@johanl19](https://github.com/johanl19) (#97).
- **Plugins, Advanced, reports and the update notes follow your language.** Their translations were there but weren't used.
  The last missing texts are in all eleven languages.
- Russian: Visualize and Decal have their proper names.
### Fixed
- **Insert ▸ File and Insert ▸ Project open their windows.** File said `'path' must be a string`, and Project "is coming soon".
  Thanks [@Staratel](https://github.com/Staratel) (#98).
- **Everything command search lists can be run from it**: Import, Export, Save, Insert Image, Create Drawing and others
  complained about a missing value. What only works from its own panel is no longer listed (#98).
- **Moved bodies in a `.shapr` file are where they belong.** Bodies a Move/Rotate had placed could come in unmoved, at
  another body's place, or not at all; copies made by one were missing. Moves, rotations, copies and deletions are now read
  for exactly the bodies they name, and saving keeps them. Thanks [@pablohc](https://github.com/pablohc) (#45).
- A faded or picked body's nearest surface could show speckles on some graphics cards.
- **Long words stay in their place**: Preferences' tabs, labels, pop-up buttons and Sync's rows; the buttons under the Items
  list; Visualization's pop-ups and a decal's file name; the Area Selection card.
- **What's New swipes sideways on a tablet**, and the Tutorials page scrolls under the title bar, not over it.
- Normal to Sketch no longer covers the project's name or a tutorial's card.
- A circle's diameter is easy to read: its dashed line stops for the number.
- The Metal graphics choice was translated as the material.

## 0.12.11-alpha
**Patterns you can make with the mouse alone, and long edges that can always be picked.**
### New
- **Circular Pattern has handles.** Three turning arrows stand around a dot on what you picked: pull one and the copies
  follow. Drag the dot first to go around somewhere else (it snaps to face and hole centers, corners and edge middles, or
  anywhere on a sketch), or click an edge, an axis or a sketch circle. The angle, the quantity, Total or Spacing, and Rotated
  or Uniform sit next to the handle. Thanks [@micide0606](https://github.com/micide0606) (#96).
- **Click another body while a pattern waits** to take it in, or to leave it out.
### Changed
- **Return takes a pattern's typed value and keeps going**; Return again (or Done) finishes. A click anywhere else takes it
  too, and the copies stay on screen while you type.
- Tab opens a pattern's quantity straight away. The words on the pills follow your language.
### Fixed
- **A pattern's quantity stays what you typed.** Pulling an arrow put it back to 3×, and Done used it as the spacing. Done now
  also takes a typed angle in Circular Pattern and Revolve. Thanks
  [@micide0606](https://github.com/micide0606) (#96).
- **A pattern's pills stay in reach**: they could end up under the History list or past the window's edge, where they couldn't
  be clicked.
- A quick pull on a Linear Pattern arrow turned the camera instead.
- **Long edges couldn't be picked near their middle in a big window**: the face next to them was. One step of the phone
  stand tutorial couldn't be finished on a large screen because of it.
- Pressing Tab while a tool waited for a value could leave the keyboard dead.

## 0.12.10-alpha
**Nine new tutorials you can click through, the whole app in twelve languages, and a bar that shows your project saving.**
### New
- **Tutorials, rebuilt.** Three beginner courses (a coaster, a pencil cup, a phone stand), then one for each tool worth
  learning: Revolve (a drawer knob), Loft (a flower pot), Sweep and Union (a coat hook), Pattern and Subtract (a birthday
  cake), Mirror (a serving tray) and Thread (a bottle neck). An animated pointer shows every move on the very thing to press,
  the step plays in the corner, sizes can be set with a button, and Do It for Me helps when you're stuck. Keep the result
  as a project of your own when you're done.
- **Saving shows how far along it is**, in a bar at the bottom right, whenever it takes a moment.
- **The whole interface in German, French, Italian, Portuguese, Russian, Japanese, Korean and Chinese**, the new texts in
  Spanish and Slovak too. Messages with a name or a number in them follow your language as well, and so do plugins, reports
  and the failure notes. Corrections are very welcome:
  each language is now a file of its own that opens in the usual translation tools, with a
  [guide](https://github.com/jackharvest/shapecraft/blob/main/docs/translating.md) for translators.
### Changed
- **Save, Close and Quit no longer freeze the window on a big project.** Saving runs in the background; closing waits for it
  with the bar showing. A save that fails keeps the project open and says why.
- The Tutorials page scrolls and wraps to the window.
### Fixed
- **Revolve, Loft, Sweep, Shell and Plane - Offset can be finished with a click.** They showed only Cancel: without a
  keyboard's Return there was no way to apply them.
- A tutorial could leave you stuck: a click on a sketch's outline opened it with nothing to do there, the sample part next to
  yours could be picked instead, and some steps needed the Space bar or Return.
- Short messages at the bottom were measured in your language but shown in English.

## 0.12.8-alpha
**A hovering stylus lights what it's over on Android, and Spanish is complete.**
### New
- **Plane squares on touch screens** (Preferences ▸ Tablet ▸ Show the plane squares when starting a sketch): tap one with
  the pen to sketch on that plane, upright ones too. Off, the pen's first stroke picks the floor or a face, as before.
  Thanks [@Capdan83](https://github.com/Capdan83) (#95).
- **The interface is in Spanish throughout**: settings, tips and suggestions included. Corrections are very welcome.
### Changed
- **A sketch hides once all its curves have been used.** Extrude a ring and the circle inside it goes along; extrude every
  letter of a text and their holes do. Separate profiles still wait their turn, and Preferences ▸ General ▸ Sketches ▸
  Stay shown until every region is used keeps it until the very last one.
- Hints on a touch screen follow your language. Reworded for the pen, they used to fall back to English.
### Fixed
- **A stylus hovering over the screen on Android lights corners, middles, centers and faces**, before it touches. The view
  wasn't redrawn until something else moved. A mouse's hover, buttons and wheel answer at once there too.
  Thanks [@Capdan83](https://github.com/Capdan83) (#95).
- A ring counted as used once the circle inside it was (they share a center), so the sketch could hide too early.
- The Project button said "to project" in languages that tell the two apart.

## 0.12.7-alpha
**3MF files open, threads come out right, and there are two new sketch tools: Slot and Extend.**
### New
- **3MF import.** Every object on the plate comes in as a mesh body where it was placed, in a folder named after the
  file, with its color. Files from Bambu Studio and OrcaSlicer bring their part names and filament colors along, and
  their modifier and negative parts stay out. The README said we could already do this. Now it's true. Thanks
  [@movh](https://github.com/movh) (#93).
- **Slot** (Sketch ▸ Slot): click the two end centers, or the middle and one end, then pull out the radius. Type the length
  and the radius and they stay as dimensions. It's held together, so the sides stay tangent and the ends round.
- **Extend** (Sketch ▸ Extend): click a line or an arc near an end and it grows to the next curve in its way; click again
  to go on to the one after. A ring shows where it will end. Return keeps it, Escape takes it all back.
- **Trim cuts splines and ellipses.** What's left is a control-point spline on the same curve.
- **Export ▸ Resolution ▸ Custom**: type how far the triangles may be off the real surface (STL, 3MF, OBJ, GLB and the
  other mesh formats).
- **The whole interface can be translated**: menus, the projects screen, Preferences, hints, dialogs, export and drawings
  follow Preferences ▸ Language (Slovak is complete; the other languages have the new text in English until someone
  translates it). Thanks [@Hardo12](https://github.com/Hardo12) (#23).
### Changed
- **Return fixes a typed size and goes on to the next.** Type a slot's length or a rectangle's width and Return: it's
  held while you aim and size the rest. Return once more finishes.
- **One undo takes a drawn shape together with the sizes typed for it**, and the drawing tool stays in your hand.
- **Failures say what's wrong in plain words** ("The walls don't fit at this thickness. Try 9.9 mm.") instead of the
  kernel's own.
- Trim and Extend show the curves alone, without fills and points in the way.
- Construction curves are drawn dash and dot, round circles and arcs too. They could look solid before.
- A typed arc radius reads "R 2 mm" at the arc, not a diameter across it.
### Fixed
- **Threads come out right.** Some everyday sizes failed (an M6 × 10 bolt), lost part of the body or had small gaps
  in their mesh. The thread is now built directly and checked against its exact volume, in about half the time.
  Thanks [@mhdthoriq14](https://github.com/mhdthoriq14) (#94).
- **Union, Subtract and Intersect no longer fail when only merging the result's faces did.** You get the result, with
  its faces as they were cut.
- A rectangle's width fixed with Tab stays as a dimension when you click the corner.
- **Low resolution exports are low resolution.** They used to write the same triangles as High.

## 0.12.6-alpha
**Everything moves now: popups grow in and out, the side columns slide.**
### New
- **F2 renames the thing you picked.** Not the project. The thing you picked. Revolutionary, we know. It works on
  anything in Items, on a face or edge (its body) and on the projects screen; Tab goes on to the next name, ⇧Tab back.
- **A step that's too big says what fits.** When Shell, Fillet, Chamfer or Offset Face can't make the size you asked
  for, the message offers one that works ("Try 9.9 mm"), tried on your part first.
### Changed
- **Popups open and close with motion.** Every menu, popover, card, toast and sheet grows out of the spot that
  opened it and shrinks back into it when it closes, quick and decelerating in, accelerating away. Each one bounces:
  it grows a few points past its size and settles back, and swells a little before it's pulled away. A sheet over a
  dimmed window (Preferences, Keyboard Shortcuts) grows out of its middle while the dim fades in under it.
- **The side columns slide.** Hiding Items or History throws the column off the side after a small lean the other
  way; showing it springs it back in with a few points of overshoot, and the tools beside it ride along.
- Opening a project dissolves the projects screen into it (and closing one dissolves back). A newly picked
  Preferences tab fades in while the highlight glides over to it; History, Visualize and a drawing's properties
  fade into each other.
- **Buttons press in.** Tool buttons and the title bar's and Items' buttons squash a little under the pointer and
  spring back when let go; their hover highlights fade in and out instead of flicking.
- **The camera settles.** View changes, the view cube, Zoom to Fit and turning to a sketch plane run a hair past
  and settle, and the grid fades in going into a sketch and away leaving it.
- **Values pop onto the view.** Value pills and dimension boxes pop in from a little small, and a menu's rows come
  in one after another as it opens. The window menus (File, Edit, …) move about two and a half times faster than
  other popups, since they're opened often and in quick succession.
- **Lists glide.** History and Items rows slide to their new places when steps or items come and go, and a new
  message pushes the older ones up instead of jumping them.
- **Undo and Redo show what changed.** The bodies they change light up pale blue for a moment and fade back.
- A dialog opened over another (Navigation Presets over Preferences, export and import sheets) grows in on its own.
- **Preferences ▸ General ▸ Animations ▸ Fancy animations** turns all of this off, for slower computers. It's also
  off with the system's Reduce Motion (macOS; Animation effects on Windows).
### Fixed
- **A fault inside the geometry kernel no longer ends the app.** Offset Face on a swept tube (and Shell on one swept
  round a corner) could run OpenCASCADE into a missing edge and crash ShapeCraft. Such a fault now fails that one step,
  with a message, and your part stays as it was. Thanks [@movh](https://github.com/movh) (#91).
- **Trim takes only the piece you click.** Cutting part of a rectangle's side pulled the next side along, so it looked
  deleted. The other curves now stay put; what still holds on the rest is kept, and dimensions the cut made wrong go.
  Thanks [@micide0606](https://github.com/micide0606) (#90).
- **Union says when bodies don't touch.** Nothing was joined, nothing was said, and both bodies came out under one
  name. Now a message says so and each body keeps its own name; the step stays, and joins them if you later change
  them to overlap. Thanks [@jan-tdy](https://github.com/jan-tdy) (#92).
- The Escape that closes Preferences, Search or another popup no longer also reaches the workspace behind it (it
  used to leave the sketch too).
- **Renaming something inside a closed folder** opens the folder. It used to leave every key dead, with no field to
  type in. Reveal in Items Sidebar opens nested folders too.

## 0.12.0-alpha
**Open the parts other CAD systems save: SolidWorks, NX, Solid Edge and JT. Export FBX and VRML.**
### New
- **Open SolidWorks parts.** File ▸ Import File takes `.sldprt` files and brings in the part's solid bodies exactly,
  as if it were a STEP file: same faces, same sizes, ready to model on. A part with several configurations comes in
  as the first one. Parts saved from SolidWorks 2015 on read best; some older ones don't open yet and say why.
  No SolidWorks needed.
- **Open NX, Solid Edge and JT files.** File ▸ Import File also takes NX parts (`.prt`), Solid Edge parts and sheet
  metal (`.par`, `.psm`, `.pwd`) and JT files saved with exact geometry, and brings their solids in exactly. A JT
  assembly brings in every part, each where its own file puts it for now. A JT saved for viewing only (meshes, no
  exact geometry) says so instead of coming in empty.
- **Edges rounded against an edge come in.** Parts with a round that rolls along a face and an edge, which some
  Parasolid, SolidWorks, NX and Solid Edge files have, used to stop the import; they read now.
- **A second geometry kernel, in pure Rust (in testing).** Preferences ▸ Advanced ▸ Geometry Kernel picks between
  Open CASCADE (the default) and a new kernel written entirely in Rust, built on the open-source Arris kernel. It
  models exactly (sketches, extrude with draft, revolve, loft, sweep, threads; booleans, fillets, chamfers, shells,
  offsets, Offset Edge, deleting holes and pockets; drawings; STEP with part names and colors, IGES solids both
  ways, and the other files Open CASCADE opens) and passes 179 of the 190 modeling checks Open CASCADE does. Wrap &
  Emboss works on cylinders and cones as Open CASCADE's does (profiles reaching most of the way round included), and
  variable-radius fillets ease from one radius to the other the same way, on straight edges between flat faces.
  Fill, Project as Edge, moving or scaling an edge on its own and two-distance chamfers work in the common cases
  (flat openings, outlines that land inside a face, round rims and straight edges, chamfers on outside edges) and
  explain the rest. The Advanced tab says what each kernel is the better pick for and why ShapeCraft keeps two (no single point of failure), and lists what Arris does the same, what works with limits, and what still needs Open
  CASCADE; while it runs, setback corners are greyed out and say why. IGES files of loose trimmed surfaces still need Open CASCADE to open, and say so. Most modeling runs
  as fast or faster than on Open CASCADE (fillets, chamfers, shells and lofts several times faster); cuts into faces
  full of holes and threads are slower. Projects made with it live in a folder of their own, so your work stays on
  Open CASCADE while you try it. Restart to switch. For developers: `--kernel rust` or `SHAPECRAFT_KERNEL=rust`, and
  the command-line tools build without Open CASCADE at all (`cargo build -p shapecraft-cli --no-default-features`),
  checked by CI on every push.
- **Export to FBX and VRML.** File ▸ Export to ▸ FBX… writes a binary FBX that Blender, Unity and Unreal open with
  each body as its own object, in its color, the right way up and at its real size. VRML… writes a `.wrl` for older
  viewers and simulators.
### Fixed
- **Wrap & Emboss reaching most of the way round a cylinder** raised nothing (the profile came out on the wrong side
  of the face); it raises and engraves the whole profile now.

## 0.11.2-alpha
**Sketches you can shape by dragging, and a fillet's edges you can change afterwards.**
### New
- **Drag a sketch's curves straight in the view.** With no tool running, press on a curve and drag: a rectangle's
  side slides and the rectangle stays square, its corner moves with the opposite corner held, a circle's rim sets
  its size, a polygon or an ellipse grows or shrinks about its middle, and a loose line slides sideways. The sizes
  show as you drag, it snaps to the grid, and one undo takes it back. Before, the drag started a selection box.
  Thanks [@barnabasjohnthomas](https://github.com/barnabasjohnthomas) (#87).
- **A rectangle has a middle point.** It shows as a dot, and the pointer snaps to it as Center, so a circle or a
  line can start right in the middle without construction lines. Thanks [@micide0606](https://github.com/micide0606) (#86).
- **Change a fillet's or chamfer's edges afterwards.** In the step's card, Edge ▸ Edit... rolls the model back to
  just before the step with its edges picked: click edges to add or remove them, then Done. Escape leaves it as it
  was. Thanks [@barnabasjohnthomas](https://github.com/barnabasjohnthomas) (#89).
### Fixed
- **A value typed into a sketch dimension is kept when you click away.** It's applied as if you'd pressed Return;
  before, it was thrown away. Thanks [@barnabasjohnthomas](https://github.com/barnabasjohnthomas) (#88).

## 0.11.1-alpha
**Plugins and Report a Problem work on Android.**
### Fixed
- **Android: plugins can be added and go online.** The app now has Android's network permission and its own
  plugins folder, and it checks secure connections with the certificates it carries. Before, adding Generative
  Render, and Report a Problem, failed on Android.
- **Android and iPhone: links open.** Sign In with OpenRouter, the Free Chat sites and the plugin links now open
  in the browser.

## 0.11.0-alpha
**Plugins: add only what you want, and the first one puts your model in any scene, with your own AI and no limits
of ours.**
### New
- **Plugins.** ShapeCraft stays lean, and bigger optional features come as plugins you add from Preferences ▸
  Plugins ▸ Browse. Each one shows exactly what it may do before you add it (which sites it talks to, whether it
  sees the view), runs sealed off from your files and computer, and can be switched off or removed any time. Adding
  one shows its progress and what to do next.
- **Generative Render (a plugin).** In Visualization, describe a scene and get a picture of your model in it.
  - **Your own AI:** sign in with OpenRouter (one account, dozens of image models), paste an OpenAI or Google Gemini
    key, or run it free and offline on your own computer with ComfyUI (found by itself; FLUX.2 klein works on a
    laptop). No account at all? Switch the sheet to **Free Chat** to take your view to ChatGPT, Gemini, Copilot,
    Grok or Meta AI.
  - **Keep It Exact** keeps your model's own pixels, so the AI can't change its shape; **Let It Move** lets it
    float, turn or scale your model to suit the scene. On your own computer, ComfyUI repaints only
    the scene around your model, shadows included, so it stays exactly where it is with no second copy.
  - **History** keeps every picture on your computer, with what made it, when, and your words: Save, Copy, Use
    Prompt again, Delete. Pills on each picture say which service and model made it.
  - Every option is a tile with a small picture of what it does. 1, 2 or 4 pictures at a time, a prompt box that
    grows with your words, Edit and Try Again after a result, and a sheet you can move. On a phone held sideways the
    picture sits on the left and the options scroll beside it. ShapeCraft sets no quota.
  - See [docs/generative-render.md](docs/generative-render.md). Why a plugin: not everyone wants AI in their CAD
    app, and this way it's there only if you add it.
- **Assistants ask before they spend.** AI assistants connected to ShapeCraft (MCP) can now use plugins too, but
  anything that costs money on your account (a picture from OpenAI, Gemini or OpenRouter) waits for you to press
  **Allow** in ShapeCraft, with what it makes and what it sends. Free ones, like ComfyUI on your computer, run at once.
  See [docs/mcp.md](docs/mcp.md).
- **Write your own plugin** in Rust against a small, documented API; share it with a pull request and CI builds it
  for every release. See [docs/plugins.md](docs/plugins.md).

## 0.10.5-alpha
**Report a problem or suggest an idea without leaving ShapeCraft.**
### New
- **Report a Problem and Suggest an Idea, inside the app.** Help ▸ Report a Problem… opens a short form that becomes
  an issue on ShapeCraft's GitHub under your own name: sign in once with a code you approve on github.com, from any
  phone or computer. You choose what goes along (what failed, version and system, the recent log, a screenshot) and
  Preview shows the exact text first. Help ▸ Your Reports… shows what you've sent and whether it's been answered.
  See [docs/reporting.md](docs/reporting.md).
- **Report… on a failed step.** When a tool can't do something, its message offers Report…, with what the tool was
  asked to do already filled in. After ShapeCraft closes unexpectedly, the next start offers to report it.
### Fixed
- **Copy reaches other apps on Mac, Windows and Linux.** Show Log's Copy All and other copies stayed inside
  ShapeCraft.

## 0.10.4-alpha
**The Android download that 0.10.3 was missing, with that version's Android fixes.**
### Fixed
- **The Android .apk is back.** 0.10.3 went out without it. This one has 0.10.3's Android fixes: ShapeCraft starts
  on Android 8 to 12 and HarmonyOS again (thanks [@bootNoob](https://github.com/bootNoob), #78), and the numpad
  comes up for every value you tap on a touch screen (thanks [@Capdan83](https://github.com/Capdan83), #84).

## 0.10.3-alpha
**Android fixes from your reports: the app starts on Android 8 to 12 again, and the numpad comes up for every value
you tap.**
### Fixed
- **ShapeCraft starts on Android 8 to 12 (and HarmonyOS).** It closed straight away on anything older than Android 13,
  because it asked the system for something only Android 13 has. Building the app now checks that everything it
  needs is there on the oldest Android it supports. Thanks [@bootNoob](https://github.com/bootNoob) (#78).
- **The numpad comes up for every value field on a touch screen.** Tapping a sketch's dimension (a circle's diameter,
  a line's length, an angle) opened the field with no way to type into it unless a keyboard was attached. Now the
  numpad opens beside it, clear of the field, and a tap on the field's 123 key brings it back. Thanks
  [@Capdan83](https://github.com/Capdan83) (#84).

## 0.10.2-alpha
**.shapr projects from every year open and save, the .deb and .rpm update themselves, and a round of fixes from your
reports: the mouse wheel zooms on a Mac again, pinned measurements come off, and the booleans stay in reach.**
### New
- **The .deb and .rpm update themselves.** A Linux copy installed from the package now downloads the next one and
  installs it when you close ShapeCraft, asking for your password the way your desktop does. Thanks
  [@jan-tdy](https://github.com/jan-tdy) (#72).
- **Choose the bodies a cut works on.** In a cut's History card, Subtract From lists the bodies it cuts. Edit… lets
  you pick them in the view, × starts over, and Escape ends the picking and then closes the card. Thanks
  [@chickey](https://github.com/chickey) (#69).
- **The import screen shows what it's doing**: reading, repairing, building the bodies, with a running count and how
  long it has taken. Thanks [@chickey](https://github.com/chickey) (#70).
### Changed
- **Union, Subtract and Intersect sit higher with several bodies picked**, under Chamfer, so a short window keeps
  them in the column instead of behind More. Thanks [@jan-tdy](https://github.com/jan-tdy) (#75).
- **The Items list, reworked.** Picked rows join into one bright blue block, folders light up with what's picked
  inside them, and a hidden item shows a closed eye. A folder now has its own eye: hiding it hides what's in it without
  changing each item's own setting, so showing it again brings everything back as it was. Picking from the list is
  also much faster on big projects. Thanks [@pablohc](https://github.com/pablohc) (#77).
- **Booleans and History edits work in the background.** Union, Subtract and Intersect, and editing, suppressing or
  deleting a step, moving the breakpoint or changing a variable, show a card with Cancel when they take a while, and
  the window keeps drawing, so a slow computer no longer says ShapeCraft isn't responding. Leaving a sketch opened
  from the History without changing it no longer rebuilds the steps after it. Thanks
  [@jan-tdy](https://github.com/jan-tdy) (#59) and [@chickey](https://github.com/chickey) (#74, #76).
### Fixed
- **The mouse wheel zooms on a Mac** with mice that scroll smoothly (Logitech and others), instead of turning the
  view. Thanks [@movh](https://github.com/movh) (#81).
- **Pinned measurements come off** with their bin again. Thanks [@movh](https://github.com/movh) (#82).
- **A picked tool's icon reads clearly** on its white button in the dark theme. Thanks
  [@movh](https://github.com/movh) (#83).
- **.shapr files saved this year keep their names, folders and visibility** on import. Thanks
  [@pablohc](https://github.com/pablohc) (#79, #80).
- **One more kind of rounded offset body comes in** from big .shapr projects. Thanks
  [@chickey](https://github.com/chickey) (#71).
- **Older .shapr projects open.** Projects from before 2020, 2018 sketches, shape groups, 2024 projects saved
  without their cached history, and projects with deleted pieces left inside all import now, with their bodies,
  sketches and folders. Saving an older project writes a new project in today's layout instead of failing.
- **Saving keeps every body as one body.** Sheets, wires and bodies made of several solids are written as one body
  each, and a mesh body keeps triangles that sit outside its shell.
- **Round walls on freeform surfaces come in whole.** A wall that runs all the way round a pocket or hole on a
  freeform surface was cut into slivers on import and went missing. It now comes in as one face, and a save and
  reopen gives the same part.
- **Empty sketches survive a save.** A named sketch plane with nothing drawn on it yet stays in the project when you
  save it as .shapr.
- **Projects saved in 2024 come in as they were left.** Their history is read too, so deleted bodies and planes stay
  deleted, construction planes are planes again rather than bodies, and moved, mirrored and split bodies keep
  their names, folders and shown/hidden state. One such project failed to open at all.
- **More rounded edges read.** A fillet whose stored path runs on past the faces it rounds (common where a fillet
  meets a curved face) failed to come in, so the body was left out. It now comes in, matching the original's volume
  to within a few thousandths of a percent.
- **Domes, rounded rims and seam-crossing walls measure right.** Some curved faces from .shapr files came in empty or
  inside out: a dome closing to a point, a face bounded by a closed spline stored without end knots, and a short
  wall on a round face that crosses the place where the round surface starts over. One wallet project had bodies
  off by up to the whole body; they now match the original to within a hundredth of a percent or so.
- **Hollow lofted ducts come in.** A shelled body whose wall is an offset of a lofted surface was left out of the
  project ("offset of a C0 surface"). It now comes in, within a twentieth of a percent of the original's volume.
- **The oldest projects name their bodies as they were.** A body from a 2018 project is called "Body".
- **A copied body keeps its own name.** Move/Rotate with Copy makes a new body; it no longer takes the name and
  visibility of the body it was copied from.

## 0.10.1-alpha
**The iPhone app is back in the release, and on an ordinary iPhone it's a viewer: the whole modeler stays on the
iPhone Duo.**
### Changed
- **Other iPhones view projects.** On an iPhone that doesn't fold, a project opens sideways to look at: one finger
  turns, two pan and pinch, a double tap looks straight at a face, with the standard views, Display Modes and
  Screenshot on the right and Export under the project's name. Files from the Files app open to view too. Tools,
  new projects, tutorials, Rename and Undo stay on a computer or an iPhone Duo, which keeps the full modeler. A
  card on the first project says so.
### Fixed
- **The iPhone .ipa is on the release again.** 0.10.0 went out without it.

## 0.10.0-alpha
**Threads: pick a hole or a cylinder and it becomes a nut or a bolt, ready to print.**
### New
- **Thread.** Pick a cylindrical face and press Thread (after Visualize in the face's tools, last under Tools, or
  Tools ▸ Thread): a hole gets an internal thread, a cylinder an external one, at once. Choose ISO metric (M0.35 to
  M600, coarse and fine pitches), ANSI inch (#0 to 4", UNC/UNF/UNEF) or ACME, right or left hand, the whole face or
  a custom length from either end. The size starts at the one nearest the face; change it from the pill on the model,
  by typing a diameter, or in the card behind the button's ≡. Threads are modelled at the standard's medium fit
  (6g bolt, 6H nut), and a Thread step in History changes later like any other.
- **Print Fit for threads.** FDM prints swell, so a bolt and nut modelled exactly can jam. Print Fit (Snug 0.1 mm,
  Normal 0.2 mm, Loose 0.3 mm, or your own Clearance) makes a bolt that much smaller and a nut that much larger all
  round. ShapeCraft remembers the setting for your next thread, so both parts get it.
- **Bolts and nuts line up.** Every thread of the same pitch on the same axis line follows one helix, so a bolt and
  its nut threaded separately, at any length or height, screw together without turning one of them to match.

## 0.9.4-alpha
**Big boards come in with their colours, sketching on them is fast, and editing an early import no longer means
waiting for it all over again.**
### New
- **Imports keep colours set on single faces.** STEP files and .shapr projects that colour faces one by one (a PCB's
  solder mask, pads and sockets) come in with those colours, any number of them per body, and STEP exports write
  them back out. Thanks [@chickey](https://github.com/chickey) (#65).
- **Offset Edge on a face's outline.** Sketching on a face, pick edges of the body lying on the sketch and Offset
  Edge them (Chain grows them to the whole outline); clicking the lit button of the running sketch tool puts it down
  so you can pick. Double-clicking the body there now leaves the sketch with the body selected. Thanks
  [@chickey](https://github.com/chickey) (#67).
- **Windows on Arm download.** The native Arm64 MSI and portable zip that missed 0.9.3 are in this release. Thanks
  [@Hobbesdcc](https://github.com/Hobbesdcc) (#61).
### Changed
- **Changing a History step only reruns that step and the ones after it.** On a big import, changing a later
  extrude went from about a minute (the whole file was read again) to a fraction of a second. Thanks
  [@chickey](https://github.com/chickey) (#68).
- **Sketching on a face of a big model is smooth**, and the model stays solid while you sketch on it, its colours
  softened, so a dark board doesn't vanish. Thanks [@chickey](https://github.com/chickey) (#67).
- **Shell, Fillet and Chamfer work in the background with Cancel** when they take a while, as Offset Face does, so
  the window keeps drawing on a slow computer. Thanks [@jan-tdy](https://github.com/jan-tdy) (#59).
### Fixed
- **.shapr import: closed walls stored as rim rings come in whole.** A body whose wall lost a strip and turned
  invalid now imports with the right volume and size. Thanks [@pablohc](https://github.com/pablohc) (#63, #64).
- **.shapr import: bodies sharing a name land in their own folders**, and a hidden folder hides the bodies it holds,
  not others. Thanks [@pablohc](https://github.com/pablohc) (#66).

## 0.9.3-alpha
**Offset Face no longer freezes the window on big parts or slow computers, and Windows on Arm gets its own download.**
### New
- **Windows on Arm.** Each release now has its own Arm64 download (MSI and portable zip) for Snapdragon and other Arm
  laptops, so ShapeCraft runs natively instead of through emulation, and updates pick the Arm64 file. Thanks
  [@Hobbesdcc](https://github.com/Hobbesdcc) (#61).
### Changed
- **Offset Face works in the background when it takes a while.** A quick offset lands at once as before; a long one
  shows a small card with how long it has been working and **Cancel**, while the window keeps drawing (so the
  desktop no longer says ShapeCraft is not responding). Its live preview is worked out in the background too and
  gives up after 20 seconds instead of holding the window. Thanks [@jan-tdy](https://github.com/jan-tdy) (#59, #52).

## 0.9.2-alpha
**More from your reports: a built-in log, a real-size view, and whole texts picked in one go.**
### New
- **Help ▸ Show Log…** shows what ShapeCraft said while it ran (each step and how long it took, warnings, errors),
  with Copy All and Show in Folder. It's also kept as `shapecraft.log` next to your settings, so you no longer need a
  terminal to see it. Thanks [@jan-tdy](https://github.com/jan-tdy) (#54).
- **View ▸ Actual Size** zooms so 1 mm of your model is 1 mm on the screen, to hold a part or a ruler against. The
  first time, a bank card drawn on screen is matched to a real one (View ▸ Calibrate Actual Size… to redo it).
  Thanks [@jan-tdy](https://github.com/jan-tdy) (#62).
- **Right-click a letter ▸ Select Whole Text** picks every letter of a text at once, leaving out the insides of
  letters like O and B, ready to extrude. Thanks [@jan-tdy](https://github.com/jan-tdy) (#49).
### Changed
- **Tutorials: a new instruction swells and glows for a moment** at the top of the window, so it isn't missed next to
  the picture at the bottom left. Thanks [@jan-tdy](https://github.com/jan-tdy) (#48).

## 0.9.1-alpha
**Fixes from your reports: sketches stay out while they still have profiles to use, text is easier to set up, and an
emptied body can't block extruding any more.**
### Changed
- **A sketch stays shown until every profile in it is used.** Extrude one of four holes and the other three stay
  there for the next pull; the sketch hides once the last one is used. Thanks [@jan-tdy](https://github.com/jan-tdy) (#53).
### Fixed
- **"bounds failed: shape has no extent" no longer blocks extruding.** A cut that would take away all of a body is
  refused with a message instead of leaving an empty body behind, and an empty body already in a project is passed
  over, so new sketches extrude again. Thanks [@jan-tdy](https://github.com/jan-tdy) (#50).
- **Scrolling the Add Text font list scrolls the list.** The view behind the Add Text dialog no longer zooms while you
  scroll over the dialog or its font list. Thanks [@jan-tdy](https://github.com/jan-tdy) (#57).
- **Capital Height takes any value you type**, like 0.5 mm or 1.5 mm. Before, a value starting with 0 or holding a
  decimal point couldn't be typed. Thanks [@jan-tdy](https://github.com/jan-tdy) (#58).
- **.shapr import: a closed wall stored as two faces joins into one**, so a solid that came in invalid, with the wrong
  volume and size, imports whole. Thanks [@pablohc](https://github.com/pablohc) (#55, #56).

## 0.9.0-alpha
**ShapeCraft on iPhone: the whole modeler as a native app, laid out for a phone, iPhone Duo included.**
### New
- **A native iPhone app.** The same modeler, kernel and files as on a computer, in a layout made for a phone: icon
  columns down the sides, menus as iOS sheets, the system font, and buttons kept clear of the status corner and the
  home bar. Download the `-ios-arm64.ipa` from the release and sideload it with AltStore, Sideloadly or a similar
  tool, signed with your own Apple account, or build it yourself ([docs/ios.md](docs/ios.md)).
- **Fingers move the view, a stylus works the model.** One finger turns the view, two pan and pinch, a double tap
  zooms to a face and a three-finger swipe undoes or redoes. A stylus taps, draws and drags handles, and a drag on
  empty space draws a selection box. The stylus never moves the camera.
- **Made for the iPhone Duo.** Folded, the front screen holds your projects upright. Open it up to model on the inside
  screen. A project started on the front screen waits with an "Open up to model" card and picks up when you unfold.
  The projects screen puts its buttons in iOS's vertical bar, and its pages scroll and glide like iOS.
- **On other iPhones** projects show upright, and a project turns the phone sideways.
- **Import and Export use the Files app** on iPhone, and projects live where the Files app can see them.
### Changed
- **On every touch screen a stylus works the model and never moves the view** (Android and the iPad page too): a
  stylus drag on empty space draws a selection box instead of turning the view. Fingers move the view.
### Fixed
- **The "STLs stay light" card on the home screen shows its picture.**

## 0.8.7-alpha
**One Mac download for every Mac, sturdier .shapr and STEP imports, and a round of everyday fixes: Measure snaps and
moves its points, + and - zoom, and sketches can be copied.**
### New
- **Measure's points snap and move.** In Point-to-Point Distance and 3-Point Angle a click near a corner, an edge's
  middle or a circle's center takes that exact point, and a placed point can be dragged to another one. Thanks
  [@jan-tdy](https://github.com/jan-tdy) (#33, #36).
- **+ and - zoom the view** in and out, about the pointer. Thanks [@jan-tdy](https://github.com/jan-tdy) (#34).
- **A picked round face shows its height beside its diameter** in the bottom pill ("1 face | ⌀ 14 mm | ↕ 18 mm").
  Thanks [@jan-tdy](https://github.com/jan-tdy) (#35).
- **Sketches can be copied and pasted.** Pick a sketch in Items, Copy (⌘C / Ctrl+C) and Paste: a whole copy lands in
  place ("Sketch 01 (1)"), ready to move. Thanks [@jan-tdy](https://github.com/jan-tdy) (#37).
### Changed
- **The Mac download is now a single universal app** that runs natively on Apple silicon and Intel Macs, so there's
  no longer a choice to make on the download page. Copies already installed update into it on their own, as usual.
- **Large models stay smooth when the pointer moves or much is picked:** only the bodies whose edges change are
  redrawn, and a big selection is looked up once per frame (about 93 ms to 35 ms per pick change on 1,763 bodies).
  Thanks [@chickey](https://github.com/chickey) (#29).
- **A .shapr import keeps the file's own folder tree,** every folder in its order with each body where the file lists
  it, and a STEP assembly comes in as nested folders instead of one flat folder per path. Thanks
  [@pablohc](https://github.com/pablohc) (#43).
### Fixed
- **On Linux the window keeps answering while a file dialog is open,** so the desktop no longer offers to close the
  app ten seconds into browsing. Thanks [@pablohc](https://github.com/pablohc) (#41).
- **A STEP file with bodies that have no triangles no longer closes the app when it's shown.** Thanks
  [@pablohc](https://github.com/pablohc) (#39, #40).
- **.shapr bodies on the offset of a sweep carried on by a straight piece import** instead of being left out as
  "offset of a C0 surface". Thanks [@pablohc](https://github.com/pablohc) (#42, #44).
- **A size typed right after placing a circle's center (or a rectangle's corner) shows its field** before the pointer
  moves; Return makes the shape at that size. Thanks [@jan-tdy](https://github.com/jan-tdy) (#32).
- **Undo and Redo from the window menu (Ctrl+Z on Linux and Windows) put the running tool down first,** as ⌘Z and the
  on-screen buttons already did. Thanks [@jan-tdy](https://github.com/jan-tdy) (#38).

## 0.8.5-alpha
**Large projects import, save and select much faster, and .shapr imports bring in more of the model.**
### Changed
- **Big projects are much quicker to work with.** A .shapr import rebuilds its bodies on several cores (157 s to 38 s
  on a project of about 1,700 bodies), saving no longer slows down with the square of the body count (over ten
  minutes to about 14 s), picking something with History open no longer replays the whole history on every click,
  and autosave writes in the background so the window keeps answering. Thanks
  [@chickey](https://github.com/chickey) (#28).
### Fixed
- **.shapr imports bring in imported bodies that nothing changed afterwards,** which could be missing before, give
  bodies that a later step changed the names they have in the file, and accept a face on the offset of a sweep whose
  path changes speed (it was refused as a crease). Thanks [@chickey](https://github.com/chickey) (#27).

## 0.8.4-alpha
**.shapr imports with slow free-form bodies finish in seconds, not minutes.**
### Fixed
- **Importing a .shapr file no longer spends minutes measuring free-form bodies.** Each body gets a few seconds to be
  measured exactly; one that would take longer is measured from its triangles instead, so the import finishes. Exports
  back into the file still recognise it. Measure does the same, and says when a volume is approximate. Thanks
  [@chickey](https://github.com/chickey) (#26).
- **Quitting while such a measurement was still running in the background could crash on the way out;** it now
  closes cleanly.

## 0.8.3-alpha
**Box selection in a sketch picks its curves and points, picked profiles are easier to read, and imports get a proper
screen.**
### Changed
- **While a file imports, the window shows it:** a calm full-window screen with the file's name and a turning badge,
  and Cancel underneath (or Escape), instead of a small card over the project.
- **A box dragged inside a sketch filters by All Items, Edges (E), Points (P) and Constraints (C).** It picks the
  sketch's curves or their points, not its regions; to pick regions with a box, exit the sketch and use Faces (F).
  This replaces the 0.8.1 change for #19. Thanks [@leo-smi](https://github.com/leo-smi) (#19).
- **Picked sketch profiles are a darker orange,** brighter while the pointer is over them and fainter while a box is
  still choosing them, so the lines and the Extrude arrow stay easy to see.
### Fixed
- **Normal to Sketch no longer sits on top of the Area Selection banner;** it moves below it while you drag a box.
- **Pressing Return in Import Preferences, Export or Import Project no longer also opens Search Commands.**

## 0.8.1-alpha
**Big imports no longer freeze the window, more .shapr projects come in whole, and Slovak.**
### New
- **Imports run in the background.** A big STEP, IGES, Parasolid or .shapr file no longer freezes ShapeCraft while it
  comes in: a card shows the file and the time so far, and **Cancel** stops it and leaves the project as it was.
  Thanks [@chickey](https://github.com/chickey) (#22).
- **Slovenčina** in Preferences ▸ Language. Thanks [@Hardo12](https://github.com/Hardo12) (#17).
### Changed
- **Faster orbiting on big models.** Bodies outside the view aren't drawn, and closed solids skip the back of their
  faces (sheets, open meshes and Section View still show both sides). Thanks [@chickey](https://github.com/chickey)
  (#24).
### Fixed
- **Box selection in a sketch takes its regions with Faces (F).** Dragging a box over a sketch you're drawing and
  pressing F used to pick nothing. Thanks [@leo-smi](https://github.com/leo-smi) (#19).
- **Importing a .shapr file with very dense free-form surfaces no longer hangs** working out their volume: such a body
  is measured from its triangles in seconds. Thanks [@chickey](https://github.com/chickey) (#20).
- **STEP import with Quality healing can't hang on one bad shape any more.** A repair that runs past 20 seconds is
  tried again without its slowest step, and after that the shape comes in unrepaired, with a note saying how many.
  Thanks [@chickey](https://github.com/chickey) (#21).
- **.shapr projects come in whole more often:** lemon-shaped tori (an enclosure lost 6 of its 29 parts), offset
  surfaces on smooth B-spline faces (a chair lost 3 parts), a torus face that came in inside out, and construction
  planes made from a face offset all read correctly now.
- **Exporting back into a .shapr project says when an edit can't be kept in that file** (a rename or color change
  on a body it can't place) instead of quietly dropping it.

## 0.8.0-alpha
**STL and OBJ files stay light mesh bodies, .shapr projects with meshes open in seconds, and new ways to install.**
### New
- **Mesh bodies.** STL and OBJ files come in as mesh bodies, as they are, in a folder named after the file ("Mesh body
  01"): a 20,000-triangle part takes a second instead of minutes. Click one to pick it whole; Move/Rotate, Scale,
  Patterns, Translate, Rotate Around Axis, Mirror, Split Body and Visualize work on it, and Union, Subtract and
  Intersect combine it with other bodies (mesh or not) while it stays a mesh. Open (unclosed) meshes take no
  booleans. Tools that need exact faces (Fillet, Shell, Offset Face…) don't show for a mesh.
- **Sketch next to a mesh:** Sketch on Face (right-click) sketches on the triangle under the pointer, and an extrude
  from there makes its own body, ready to Subtract from the mesh or Union onto it. Measure, Section View and Wireframe
  (which shows a mesh's outline) work on mesh bodies too, and exports include them.
- **Windows: an MSI download.** Double-click it to install ShapeCraft for yourself, no administrator needed (or for
  everyone with `msiexec /i … ALLUSERS=1`). It shows up in Apps & features and updates itself like before.
- **Linux: .deb and .rpm packages** for Debian, Ubuntu, Fedora and openSUSE. They put ShapeCraft in your app menu and
  `shapecraft` on your PATH; install the next version's package to update.
### Changed
- **Projects keep mesh bodies in a small file of their own** (a `meshes` folder) instead of the STEP file, so saving is
  quick. Projects with mesh bodies need this version or later to open.
- **Windows copies from the setup program move to the MSI at their next update,** in the same folder, with your
  shortcuts and settings kept. The setup program download stays for a few more versions and then goes away.
### Fixed
- **Opening a .shapr project with mesh bodies (imported STLs) no longer freezes ShapeCraft** (Windows called it "Not
  Responding"): every triangle used to become an exact face, and saving those took minutes. They stay mesh bodies now.

## 0.7.10-alpha
**Move arrows take a click, and tablets get easier sketching and tutorials you can finish.**
### Fixed
- **Clicking a Move/Rotate arrow picks that arrow** and opens its value box, ready for a distance or angle, instead of
  selecting whatever was behind it (or clearing the selection). The same goes for Scale and Pattern handles,
  Rotate Around Axis and the single arrow of Extrude, Offset Face, Chamfer/Fillet and the others. Typing into Move
  now shows the full value box at the arrow, with Copy moved past it. Thanks
  [@ryansinclair14](https://github.com/ryansinclair14) (#18).
- **Tablets: a finger turning the view no longer drags an unfinished line or rectangle along.** It stays where the
  pen left it. Thanks [@joravarsinghing](https://github.com/joravarsinghing) (#14).
- **Tablets: Line only turns into a circle for a quick round stroke.** Steering a line to fix its angle or length
  keeps it a line, and Preferences ▸ Tablet ▸ Pen turns the circle gesture off. Thanks
  [@joravarsinghing](https://github.com/joravarsinghing) (#14).
- **Tutorials on tablets can be finished.** The step's instruction shows under the project name instead of hidden
  behind it, the words talk about taps, the pen and the value keypad instead of keys, and a step that needs a
  sketch on a face offers Sketch. Thanks [@joravarsinghing](https://github.com/joravarsinghing) (#15).
### New
- **Tablets: Cancel for an unfinished shape.** While a line, rectangle, circle or other shape is half drawn, Cancel
  at the bottom drops it and keeps the tool; lines you finished stay. Thanks
  [@joravarsinghing](https://github.com/joravarsinghing) (#14).
- **Tablets: Undo and Redo in tutorials,** under Retry, so a slip takes one step back instead of starting the step
  over. Undo stops where the step began. Thanks [@joravarsinghing](https://github.com/joravarsinghing) (#16).
- The on-screen Undo and Redo on tablets end the running tool first, as ⌘Z does.

## 0.7.9-alpha
**SVG export now writes your sketches as clean, true-size outlines for laser cutters, CNC and vector apps.**
### Changed
- **File ▸ Export to ▸ SVG… exports sketches, not the drawing sheet.** Each visible sketch (hidden ones too with
  Include Hidden Items) is drawn face on, whatever plane it's on, as a thin black outline. Several sketches give
  one SVG each, named after them, in a .zip. The menu item saves straight away with your last SVG settings; the
  Export dialog's SVG row shows them and says what will be drawn.
- **True size in any app.** The file gives its width and height in millimetres, so Inkscape, Illustrator, Shaper
  Origin and laser software open it at real size, whatever DPI they assume. DPI (96) still sets the pixel grid.
- **Curves stay curves.** With Keep Curves (on), arcs, circles and ellipses are written as arcs and splines as exact
  Bézier curves, instead of hundreds of short lines. Off, they're split into points at the Resolution you choose
  (0–100).
- **Join Segments** (on): connected lines and curves become one shape, closed when they meet, so an outline cuts in
  one pass. Off: each line, arc and circle is its own shape.
- **Export what you pick.** Select sketches, sketch curves, regions or flat faces of a body before exporting and
  only those are drawn (a face as its outline). With nothing picked, every visible sketch is.
- **Text is exported as its letters' outlines**, ready to cut or engrave.

  A drawing sheet still exports as SVG from the Drawings workspace's Export.

## 0.7.7-alpha
**ShapeCraft for Android comes with each release, signed so later versions install over it, and a simpler first run on touch screens.**
### New
- **An Android APK on the Releases page** (`shapecraft-<version>-android-arm64.apk`, arm64, Android 8.0+). Every
  version is signed with the same release key, so a new one updates the installed app and keeps your projects. A copy
  from an earlier test build (debug-signed) has to be uninstalled once first. Follow-up to
  [@joravarsinghing](https://github.com/joravarsinghing)'s #3 (#8).
- **Ready for Google Play later.** When ShapeCraft comes to the Play Store, it will use the same app ID and the same
  signing key as these APKs, so the copy you install from here should be able to take its updates from Play
  without uninstalling, if you'd rather update that way.
### Changed
- **The first run on a tablet offers two choices, not three:** Apple Pencil or Mouse or Trackpad on an iPad, Stylus
  or Mouse and Keyboard on Android. Fingers always move the view, so their gestures are in the pencil's list instead
  of a choice of their own. A USB-C or Bluetooth mouse on an iPad works too: click and right-click as on a computer.
- **"Apple Pencil (or Stylus) may not be connected" explains itself.** Tap it for what's needed: a connected stylus
  that the device sees as a pen (Apple Pencil, S Pen, a USI pen), since rubber-tip styluses count as fingers and
  fingers only move the view. **Use a Mouse** switches to the mouse instead. It comes back for a moment when a
  finger taps the model before any pen has, and never shows for mouse or trackpad users.

## 0.7.6-alpha
**Patterns take a typed quantity, value boxes insert and create variables, and Android opens and saves files anywhere.**
### New
- **Type a pattern's quantity.** In Linear and Circular Pattern, Tab moves the value box from the spacing (or angle)
  to Quantity and back, and a click on the Quantity pill opens it. Whole counts from 2 to 500; variables work too.
  Thanks [@leo-smi](https://github.com/leo-smi) (#6).
- **Insert a variable from the value box.** The x+ button at the end of the box lists the project's variables with
  their values; pick one to put its name in. It shows once the project has variables. Follow-up to
  [@kiroandyor-create](https://github.com/kiroandyor-create)'s #5 (#11).
- **Create a missing variable from the box.** Typing a name that isn't a variable yet (`20 + w`) and pressing Return
  offers **Create w…** under the reason: give it a value and a type, and the box applies at once (#12).
- **Android: open, import and export through the system's file picker.** Files, Drive, Dropbox, USB storage and any
  other place Android offers, and ShapeCraft's projects folder shows up in Files and every file picker as
  "ShapeCraft". Follow-up to [@joravarsinghing](https://github.com/joravarsinghing)'s #3 (#7).
- **Android: the first run asks Stylus, Fingers or Mouse and Keyboard**, then shows that one's controls; a mouse
  goes on to how the view moves (#10).
### Changed
- **Android phones keep the view clear.** On screens under 600 dp across, Items starts folded away (its button opens
  it) and the tool columns show icons only; Preferences ▸ Menu Labels brings the words back (#9).
- **The Variables window reads a bare length in the project's unit**, as value boxes do. Saved projects keep their
  meaning: a value saved as a plain number shows with "mm" after it in an inch project (#13).
- **Hints for the pattern tools** say how to set the quantity.
### Fixed
- **A click on the pattern's Quantity pill** put its count into the spacing (#6).
- **The drawing holds still while the pointer is over the value box**, so its buttons can be reached while drawing.

## 0.7.5-alpha
**Value boxes take variables, expressions and units. Phones are landscape only.**
### New
- **Type variables and expressions into any value.** Once a tool's value box is open, letters go into it instead of
  running shortcuts, so `box_width * 2` or `wall + 3 mm` works wherever a number does: tool values, sketch
  dimensions, the step card and History. Use `+ - * / ^` and brackets, and functions such as `sqrt`, `round`,
  `floor`, `ceil`, `abs`, `min`, `max`, `avg`, `mod`, `sin`, `cos`, `tan`, `asin`, `atan2`, `radians` and `pi()`.
  Mix units freely: `5 mm + 2 cm`, `1' 6"`, `1 1/2"`, `2 ft + 3 in`, `30 deg` (`mm`, `cm`, `m`, `in`/`"`,
  `ft`/`'`, `deg` and their long names). A number without a unit is in the project's unit, and a value that uses a
  variable follows it when the variable changes. Thanks [@kiroandyor-create](https://github.com/kiroandyor-create) (#5).
### Changed
- **Phones run ShapeCraft sideways.** The Android app stays in landscape (either way round) on screens under 600 dp
  across, and the tablet page in a phone's browser asks you to turn the phone when it's upright. Tablets and opened
  foldables still turn freely.
- **A value that doesn't work says why.** A yellow warning sign shows beside the value box while what you've typed
  doesn't make a value; Return then keeps the box open with the reason under it, instead of using the dragged value.
### Fixed
- **Typed lengths in inch, foot, centimeter and meter projects.** A plain number typed while drawing or pulling was
  read as millimeters; it now uses the project's unit, as the step card and History already did.

## 0.7.3-alpha
**ShapeCraft runs on Android: a first test build of the app, and the command-line tools with the full modelling kernel.
Touch screens get the Pencil's own gestures.**
### New
- **The Pencil on touch screens.** Hold it still, then drag, for an Area Selection (right for what's fully inside,
  left for what it crosses); a plain drag on nothing turns the view. **Sketch** has Line ready at once with no
  plane to pick: the first stroke draws straight onto the floor grid or a face, and a stroke that bends round
  becomes a circle around where it started. A tap on a tool's value opens a number pad beside it (digits, minus,
  backspace, ✓) when no keyboard is attached. A note under the title says when no pen has been used yet.
- **Items on touch screens.** Finger-sized rows with the eye always shown, the filter as the panel's title, and
  **Rename**, **Delete** and **More…** along the bottom acting on what's selected (More… holds Invert Body
  Visibility, Show Hidden Bodies, New Drawing…, Reveal Selection, Zoom to, Isolate and Show/Hide).
- **The ⋯ menu** on touch screens has **Import ›** (File…, Project…, Image…) and **Export to ›** (Export…, Export to
  Slicer…, Quick Export, Open Screenshot Tool…, Open Visualization…).
- **Touch screens (Android, and the tablet page) work like a CAD app on iPad.** The Pencil picks, draws and drags
  handles; fingers only move the view: one finger turns it, two pan and pinch, a double tap zooms to a face, and a
  three-finger swipe left or right undoes or redoes. Undo and Redo also sit at the bottom of the tool column. There
  is no title bar: the project name floats over the view (a bar across the top when the screen is upright), a tap on
  it renames the project, and its ⋯ menu holds Import, Export, Help and Settings. Settings closes from its corner,
  History starts closed, the Items column starts at its iPad width, labels are a little bigger, and keyboard
  shortcuts stay out of sight until a keyboard is attached. On Android everything is drawn at the size it has on an
  iPad.
- **ShapeCraft for Android (test build).** The whole app, the same interface as on the desktop, as an APK for
  arm64 phones and tablets (and x86_64 for emulators) on Android 8.0 or later. A stylus draws and edits like a
  precise mouse, hovering included; fingers move the view, as on the tablet page. A mouse works with all its buttons
  and the scroll wheel. The interface scales to fit small
  screens (sideways works best on a phone), the on-screen keyboard opens for text fields, and a hardware keyboard
  types numbers into tools. The launcher icon is an adaptive icon: the blue tile fills the device's icon shape.
  Projects live in the app's own storage; exports go to its folder under Android/data, which a computer can read
  over USB. Opening files from elsewhere on the device isn't there yet. Build it with `cargo xtask android-apk`; the Android CI job
  builds it too. See `packaging/android/README.md`.
- **Android build of `shapecraft-cli`** (arm64, plus x86_64 for emulators). It is one self-contained executable,
  with OpenCASCADE built by the Android NDK and linked in. It is aligned for the 16 KB memory pages Android 15+
  devices use, and it runs on Android 8.0 and later. Build it with `cargo xtask android-occt`, then
  `cargo xtask android-cli`. `cargo xtask android-smoke` runs a modelling test on a device or emulator: extrude,
  fillet, boolean, STEP out and back in. The volumes must match the geometry, and they match the desktop exactly.
  A weekly CI job builds it and runs the test on an Android 15 emulator. Thanks
  [@joravarsinghing](https://github.com/joravarsinghing) (#3).
### Changed
- **Hints on a touch screen** say tap, not click, and leave out the keys; Cancel and Done lose their keycaps and grow
  to fingertip size. On the projects screen one tap opens a project, with three cards across an iPad.
### Fixed
- **Renaming with Return** (the project name, or an item in the Items panel) no longer opens Search Commands as well.
- **Preferences on a short screen** scrolls, so every setting and Done can be reached.

## 0.6.9-alpha
**Sketch on the empty background when you look straight at a plane.**
### Fixed
- **Sketching in a side view.** In Front, Back, Left, Right, Top or Bottom (or any view square to an origin plane),
  Sketch or a sketch tool (L, R, C…) now opens the sketch on the plane you're facing straight away, with the grid
  across the view and the tool ready, so clicks on the empty background draw. Before, nothing happened there unless
  you clicked the model. A click on the empty background while a sketch waits for its plane also uses the plane
  facing you when the floor can't be reached.
- **Left and Right views were swapped.** View ▸ Left (⌘7) now looks from the left side and View ▸ Right (⌘6) from
  the right, matching the view cube's labels.

## 0.6.8-alpha
**Starting a sketch no longer starts a line by itself.**
### Fixed
- **Sketch, then a click on a plane, a face or the grid** turns the view to face it and has Line ready, and that click
  only picks where to sketch: it no longer becomes the first end of a line you then had to cancel. Picking a tool
  first (L, R, C…) and then clicking still places that tool's first point.

## 0.6.7-alpha
**Coils, springs and threads from Revolve, a Screenshot mode with sizes up to 8K, more ways to measure, DWG from a
sketch, and more picture formats.**
### New
- **Revolve with a height makes a helix.** An arrow on the axis raises the profile as it turns; type an angle, press
  Tab and type the height (1080, Tab, 12 is three turns rising 12 mm). Turns that would run into each other are
  refused. Height is on the History card too, so a spring's pitch can change later.
- **Screenshot mode.** Screenshot takes the left column: Grid, Transparency and Body Edges switches, Resolution
  (Actual, Double, Full HD, 4K or 8K) and Capture. Your choices are remembered.
- **Measure: Central Distance and Parallel Distance.** From a hole's axis, a circle's or arc's center, or a body's
  center to the other pick, and between parallel faces, edges and axes. A picked arc shows its Central Angle.
- **DWG from Sketch** (File ▸ Export to): a sketch's curves as an AutoCAD drawing, like DXF from Sketch.
- **Show Versions** on a project's right-click menu opens its older versions in your backups, ready to restore.
### Changed
- **Pictures:** Insert Image, decals, custom materials and drawing-sheet images also take TIFF, BMP, GIF and ICO.
- **More of ShapeCraft is Rust.** The helix behind Revolve's height and Offset Face's choice between ways of moving
  faces are worked out in Rust, with only single geometry-kernel calls left in C++. Packaging for macOS, Windows and
  Linux, the benchmark, the icons and the website's recordings are built by `cargo xtask` instead of Python, shell
  and PowerShell scripts.

## 0.6.5-alpha

**Smoother first steps: the setup's Light and Dark pictures are the right way round, a typed extrude shows the part
it will make, and sketches show their closed shapes while you draw.**

### Changed
- **Closed shapes are tinted while you sketch.** A rectangle or circle you just closed shows its faint blue fill in
  the open sketch too, so you can see it's a profile ready to pull.

### Fixed
- **First-run setup:** the Light and Dark cards showed each other's picture when the app was in the light theme.
- **Extrude with a typed depth** drew a blue stand-in box over the new part until Done, and showed a Result badge
  for the body it was making; it now shows the new part in plain grey, the same as when you drag.
- **Command search** no longer lists History's Edit Sketch (or other steps that need a place in History) among the
  recent commands, where picking it only showed an error.
- **Tablet connections no longer drop at random** when the Mac is the host.
- **A run given its own projects folder** (`--projects`, as a tablet server uses) no longer backs up into the
  normal Work Folder's backups, where a project with the same name would have replaced the other's latest copy.

## 0.6.3-alpha

**No more crash when stretching a part a second time, value pills you can click, and edges, sketch points and sketch
profiles you can scale, move and turn right where they are.**

### New
- **Click a value pill to type into it.** The number on a handle ("19 mm", "R 2mm", "1.50×") opens the value
  field with that value selected when you click it, the same as typing would; the first key replaces it.
- **Scale on a rim.** With one round edge picked (the top of a cylinder, say), Scale works on that edge alone: the
  flat face inside it scales with it and the side follows, so pulling it out makes a taper and a one-axis pull makes
  an oval top.
- **Move/Rotate on a rim.** The same edge can be moved: the gizmo comes up at its middle, and moving it up makes the
  part taller, sideways slants it.
- **Scale and turn a straight edge.** With one straight edge picked, Scale stretches that edge about its middle and
  Move/Rotate's turning handles turn it; the faces around it follow (a face that can't stay flat bends smoothly).
- **Move a sketch point.** Pick a point (a corner, an end, a center) and press M: the gizmo sits on it, the point
  moves in its sketch, and whatever meets there comes along, keeping the sketch's constraints.
- **Two flat faces.** The bar at the bottom shows the angle between them, and the left column offers **Axis - 2
  Planes** and **Plane - Midplane**; between two faces that meet, the midplane halves the angle inside the part.
- **Copy for sketch curves.** Move/Rotate's Copy works on sketch curves: copies made in the plane join the sketch,
  copies lifted off it go to a new sketch and the originals stay.

### Changed
- **Split Body** isn't offered for a single straight edge any more (a round edge still offers it).
- **Offset Face on a whole body** picks all of its faces and starts at once, with Done showing.
- **Scale on a sketch profile** picked outside its sketch scales it right there, instead of opening the sketch.
- **Pulling a profile into a new body** shows the body a little see-through, with its sketch inside, until Done.
- **The value field** you type into is see-through over the view, and Scale shows its factor ("1.00×", up to four
  decimals) along the active handle from the start.
- **Several faces with a curved one** no longer offer Shell.

### Fixed
- **Crash when stretching a part again.** A one-axis (non-uniform) scale of a part that had been stretched before,
  or of a cylinder with a filleted or chamfered rim, could close the app. Those stretches now work.
- **Scale with one straight edge picked** scaled the whole part.
- **A handle left on screen** after running a command from the left column (Offset Face's arrow stayed up after
  Plane - Midplane, for one).

## 0.6.0-alpha

**Your projects, kept safe and on every computer: a Work Folder that autosave writes to, backups to Google Drive,
OneDrive, Dropbox, iCloud Drive, a NAS or any folder (with older versions to go back to), and a first-run setup that
asks how ShapeCraft should look and where your projects live.**

### New
- **Preferences ▸ Sync.** Three parts: your Work Folder, your backups, and the cloud storage apps found on this
  computer (Google Drive, OneDrive, Dropbox and iCloud Drive), each with its state: ready with its folder,
  installed but not signed in, a **Get** link when it isn't installed, or **Not Supported** where the app has no
  version for your system (Google Drive and iCloud Drive on Linux; add an rclone or Insync folder there instead).
  ShapeCraft finds each app's folder from the app's own settings, so a folder you moved somewhere else, or put on
  another drive, is found too.
- **Work Folder.** Where projects save as you work: Documents/ShapeCraft on this computer by default, or any folder
  you choose (a network folder works too, more slowly). **Change…** asks whether to bring your projects along.
- **The same projects on every computer.** **Work Here** puts your Work Folder in a cloud app's folder, so every
  computer signed in to it sees the same projects and Recents. Made safe for that:
  - Opening a project another computer has open asks first (**Open Anyway** or **Cancel**).
  - A project whose new shapes haven't finished syncing waits ("still syncing") instead of opening with old ones.
  - When two computers saved a project at once, its card says **2 Versions**, and **Split Off Other Version**
    (right-click) makes the other computer's version a project of its own.
- **Backups.** An ordered list you control (**Up** and **Down**): any cloud app found, or any folder or NAS share.
  The first is brought up to date first. Each keeps `ShapeCraft Backups/<computer name>/` with the same folders and
  project names as your Work Folder, so it reads well in Finder or Explorer without ShapeCraft. Turn off **A Folder
  for Each Computer** when computers share a Work Folder. A cloud backup follows its app's folder if you move it.
  - **When:** on **⌘S / Ctrl+S**, closing a project and quitting (the default, which leaves a gap to go back to), or
    a moment after every change. **Back Up Now** any time.
  - **Older versions:** each backup keeps the last 10 copies of every project it replaced (5 to 50, or off), dated,
    under **Older Versions**.
  - **Never deletes:** deleting or renaming a project on this computer leaves its backup copy alone.
  - Each backup shows how it's doing: up to date and when, backing up (3 of 12), or why it can't (a drive that
    isn't connected is tried again every 10 minutes).
- **Restore from a backup.** Backups are listed in the projects sidebar. Browse any computer's copies and their older
  versions, then **Restore** or **Restore and Open**. A restored project comes back beside your projects, never over
  one.
- **First-run setup.** After the device and navigation questions: Light, Dark or Match System; where your projects
  live (this computer or a cloud app found); and which backups to keep. New installs see it once, and so does
  everyone updating to this version.

### Changed
- **⌘S / Ctrl+S** saves as before (projects save themselves) and now also backs up.
- **Preferences** has no Account tab: there are no accounts.
- **Saves** write their temporary files under hidden names that sync apps leave alone, so a half-written file is
  never uploaded.

## 0.5.19-alpha

**Sketch on curved faces, Move/Rotate on sketches, and what you push, pull or move stays highlighted where it went.
Also an early look at ShapeCraft on your iPad (in testing): tablet access serves the app to Safari with Apple Pencil
and touch, and your projects stay on your computer. Plus sketch text on Linux systems with fonts outside the usual
folders, and a Nix development shell, both thanks to [@eamondo2](https://github.com/eamondo2).**

### New
- **Tablet access (iPad first, any browser), in testing.** An early look, not finished: expect rough edges.
  Preferences ▸ Tablet ▸ Serve ShapeCraft to browsers, then scan the QR code with the iPad's camera. The tablet gets
  the full app at its own Retina sharpness. Add it to the Home Screen and it opens full screen, like an app.
  See [docs/tablet.md](docs/tablet.md).
  - **Apple Pencil** is the pointer: tap, drag and draw, with hover highlighting on iPads that support it, and the
    palm ignored while you draw.
  - **Fingers** turn the view (one finger, even mid-sketch), pan and pinch-zoom (two). A two-finger tap undoes, a
    three-finger tap redoes, and a long press opens the context menu.
  - **Keyboards**: every shortcut on a Magic Keyboard, and a keyboard button for the on-screen one when ShapeCraft
    wants text or a number.
  - **Files**: Import and Insert pick from Files or Photos, and exports, screenshots and slicer 3MFs come back as
    downloads.
  - **Easy to hit with the Pencil**: edges and curves reach farther than with a mouse, what the hovering Pencil
    lights up stays lit until you move well away (so the tap picks it), and a tap that wobbles stays a tap.
  - **Several devices at once**, each with its own copy of the app. A second tab on the same device takes over
    and the first one waits with a **Use Here** button, instead of the two reconnecting over each other.
  - **Made for the tablet**: a first-run question (Apple Pencil, fingers, or keyboard and trackpad) with the
    controls for each, bigger project cards, and projects that open with History hidden and the Items column
    narrow.
- **`shapecraft --serve`** runs only the tablet host, with no window, for a server, VM or container.
- **Nix development shell.** `nix develop` (or `direnv allow` with nix-direnv) sets up the Rust toolchain,
  OpenCASCADE and the window libraries on Linux. Thanks [@eamondo2](https://github.com/eamondo2) (#1).
- **Sketch on a curved face.** Space or Sketch on Face over a cylinder's wall (or any curved face) starts a sketch on
  the origin plane facing you and turns to it, instead of saying it can't. Clicking a curved face while a sketch tool
  waits for a plane does nothing, and the tool keeps waiting.
- **Move/Rotate on sketches.** Pick a sketch profile and press M: the gizmo comes up on it. Clicking a sketch's curve
  opens that sketch with the curve picked, and a sketch's row in Items opens it with all its curves picked, so
  Move/Rotate and the other sketch tools act on them straight away.
- **Lift sketch curves off their plane.** The gizmo on sketch curves now has all three arrows and turns. Moving or
  turning every curve of a sketch carries its plane along; moving only some puts them in a new sketch on the moved
  plane.

### Changed
- **Moving, turning, scaling, mirroring or patterning curves inside a sketch** is part of that sketch in History,
  not a step of its own, and Done or Return after a move leaves nothing picked.
- **The History sidebar stays open** when a sketch starts with Space or Sketch on Face.

### Fixed
- **Sketch text on NixOS, Guix and similar systems.** When none of the usual font files exist, the Text tool uses
  the system's sans-serif font instead of drawing nothing, and shows that font's real name. Thanks
  [@eamondo2](https://github.com/eamondo2) (#2).
- **A face pushed or pulled with Offset Face, or moved with Move/Rotate, stays picked at its new place.** Before, the
  whole body lit up after you let go (a pocket floor pulled up, for one). The arrow or gizmo and the highlight now
  sit on the face together, drag after drag; Replace Face does the same.
- **Fillets, chamfers, Shell, Fill, Project as Edge and Wrap no longer pick the whole body afterwards.** A live fillet
  or chamfer keeps the edges it rounds drawn as picked until Done.
- **Done and Cancel leave nothing picked**, and Cancel takes a pulled result back without leaving picks that no
  longer fit the part.
- **A live Offset Face or Move** shows the short left column with the running tool lit, as Extrude and Fillet do.

## 0.5.13-alpha

**The arrows come up for whatever you pick, however you pick it: edges and faces move and turn on their own, hidden
picks show through the part, and sketch curves scale and turn.**

### New
- **Move/Rotate on faces.** Pick faces of a body and press M: the gizmo comes up at them and moves or turns just
  those faces, the rest of the body following. A flat face slides along itself, and a whole pocket or hole moves
  to a new spot.
- **Move an edge.** Pick a straight edge and press M: the gizmo comes up at its middle, and dragging it moves the edge
  while the faces beside it tilt to follow.
- **Turn faces around an edge.** Pick faces (or bodies), then Shift-click an edge: Rotate Around Axis comes up with
  that edge as the axis. A face turned about one of its own edges tilts, the rest of the body following.
- **Scale and Rotate Around Axis on sketch curves.** Pick curves in a sketch and choose Scale: the handle comes up in
  their middle. Rotate Around Axis takes more curves as you click them, then turns them about a sketch point.
- **View ▸ Visualized (⌥V) is a display mode.** The part gets the Visualize look (no edges or grid, the backdrop and
  a floor shadow) while the modeling tools, the left column and History stay where they are; what you pick is
  outlined. Pick another display mode, or press ⌥V again, to go back.

### Changed
- **Hidden picks show through.** A picked face behind or inside the part (a pocket's floor, a hole's wall), a
  picked edge, a picked body inside another and a body you point at in the Items list are drawn faintly in blue
  over whatever hides them, with their outlines. Tools started on them (Extrude, Offset Face, Fillet) show where
  they are.
- **Revolve waits for an axis.** With a sketch region picked, nothing spins and nothing previews until you click a
  line, an edge or a round face to turn it around, as it already did for a face.
- **Shift-click on something already picked takes it back out of the selection.**
- **Several faces picked:** the arrow sits on the face picked last, with a plain distance (no Total choice).
- **Fillet chosen with F or the column** shows its G1 badge from the start, and its handle sits on the newest edge (a
  face's inner loop, such as a hole's rim).
- **A picked body** draws as one solid tinted body, without its own hidden edges showing through.

### Fixed
- **Picking a body in the Items list** (or with Select All) after a face or an edge left the old Offset Face or
  Fillet arrow on screen instead of bringing up the Move gizmo. Several bodies now share one gizmo in their middle.
- **A face and an edge picked together** kept showing the face's Offset Face arrow and hint.
- **Scale in a sketch** let go of the picked curves and asked for bodies.
- **A failed step** no longer says "failed" twice ("offset failed: offset failed for this distance").

## 0.5.10-alpha

**STEP, IGES and Parasolid imports ask how to clean the geometry up, pushing a face out looks the way it will turn
out, the menus show each tool's single key, and History dims as soon as a tool starts.**

### New
- **Import Preferences.** Before a STEP, IGES or Parasolid file comes in, choose Quality (repair, rebuild edges, sew
  and simplify), Speed (take the file as it is) or Custom (pick the clean-ups one by one). "Don't show this again"
  keeps your choice.
- **Single keys in the menus.** Sketch, Transform and Tools show each tool's key (L, A, C, P, T, M, S, N, F, E, H, V,
  W; I, R and G for the Recent Spline, Rectangle and Polygon). Typing in a field and a tool's own keys, such as E
  flipping Sides while you extrude, work as before.

### Changed
- **Pushing a body's face out** shows the part as it was with the face still picked and the added volume
  see-through over it. The arrow is blue from the start, and there's no draft handle on a body face.
- **The face's tools stay in the left column** with Extrude lit after you press E, until you pull or type a depth.
- **History dims** the moment a modeling tool starts, not only once a result waits for Done.
- **Imported parts** are called "Imported 01", "Imported 02"… in each file, and nothing is selected after an import.
  Importing into a project that has work in it keeps the project's name.
- **View ▸ Show Sketches** is off by default and applies to the Visualized look. While modeling, a sketch shows or
  hides by its own eye in Items.

## 0.5.9-alpha

**Fillet, Offset Face and Extrude now wait for Return before a typed value takes effect, Return finishes a tool,
and a result waiting for Done looks the same in every tool. The home screen gets its own menus and folder commands,
the View menu shows check marks, and multi-colour 3MF files land on separate filaments in Bambu Studio and
OrcaSlicer.** Everything since 0.5.3 is below.

### New
- **Open in your slicer with one click.** Export ▸ Slicer lists an "Open in …" row for each slicer found on your
  computer. One click exports the model and opens it there.
- **Multi-colour 3MF.** Each body colour arrives in Bambu Studio and OrcaSlicer (Snapmaker Orca tested) on its own
  filament. Before, every body landed on filament 1. The slicer still picks the filament colours for those slots.
- **Home screen menus.** The home screen has its own menu bar: File (New Project, New Folder ⇧⌘N, New Folder with
  Selection ⌥⌘N, Import as new project ⇧⌘I, Duplicate ⌘D), Edit (Rename ⌘R), Go (Back, Forward, Enclosing Folder,
  Recents ⇧⌘1, Projects ⇧⌘2), View (Sort By, Search ⌘F), Window and Help.
- **New Folder with Selection** (⌥⌘N) puts the selected project or folder into a new folder in its place, with the
  name ready to type.
- **Sketch menu submenus.** Spline, Rectangle and Polygon start as the type you pick there (Rectangle ▸ 3 Points,
  Polygon ▸ Hexagon …) or as last used.
- **View menu.** Show Sketches; Lock Grid Size shows the size it would lock, with a tip that zooming changes it;
  Material, Environment and Camera Properties (in Visualization) and Drawing Properties (in Drawings). The sidebars,
  view options, display mode, units and formats show a check mark when they're on.
- **Return with nothing to finish** opens Search Commands where the pointer is.

### Changed
- **Typed values take effect on Return**, in every tool. The part, the arrow and the cut stay where they are while
  you type, and the typing box opens where the value was. Escape closes just the box; the tool stays open. Fillet
  uses the same full-size box as the other tools.
- **Offset Face** shows its value on the dashed line after the distance type. A flat face offers Offset and Total
  (its thickness). A round face, such as a shaft or a hole, offers Offset, Radius and Diameter, starts on Diameter and
  reads exactly ("⌀10 mm", not 9.98). Cones, spheres and free-form faces just offset, with the value always shown.
  The arrow is a shorter, lighter double arrow.
- **Fillet on the canvas** reads "0 mm" before you pull, then "R2 mm" with one badge, Continuity (G1 or G2). Type and
  Corner are in the Fillet card.
- **Pushing a sketch into a part** shows the picked profile in orange and the volume to be cut in faint red, with a
  thin dark rim where it ends. The part stays whole until Done, and the Result badge says Subtract the whole time.
- **While a result waits for Done**, the left column shows the usual tools with the running one lit below them
  (Fillet now too) and Isolate at the bottom. History dims its filter and steps and lists the new step only once you
  press Done. While you sketch, History dims every step but the sketch you're in, and an empty new sketch isn't listed
  yet.
- **Selection.** A round face shows its diameter at the bottom ("⌀ 10 mm"). A sphere is picked whole with one click
  and shows its diameter too.
- **Tool hints** say what to pick (faces, edges, a profile) instead of how to drag.
- **View cube.** Its edges look cut rather than rounded, its axes are shorter, and clicking near a face's edge or
  corner picks that view without having to hit the thin bevel.
- **New tools are marked.** Fill (Beta) has its own icon. It and the sketch Fillet carry a small blue dot, as do the
  Tools and More buttons that hold them. The Tools list shows Fillet and Chamfer separately and includes Fill. Scale
  and Project show their S and P keys.
- **Home screen.** New folders are called "Untitled Folder", and a folder says how many items it holds. A search that
  finds nothing says "No results for …". Project names stop at two lines.
- **Menus.** "Wrap & Emboss" and "Foot & Inch Format" show their "&". The Window menu has the system's items (Zoom,
  Fill, Center, Move & Resize, tiling) and lists the window by its project's name. A project's menus no longer carry
  the home screen's items. The .shapr format is named after its file type everywhere in the app.

### Fixed
- **Return finishes a tool.** With a result already applied and nothing typed, Return now acts as Done, as the
  button's ↵ says. Before, it applied the same result again and the tool stayed open.
- **Cancel and Escape throw a pulled result away** (Extrude, Offset Face and the rest). They used to keep it as if
  you had pressed Done.
- **Offset Face on a cone** showed a wrong diameter ("⌀15.6576 mm"), and on a sphere it offered Total. Both now
  just offset.
- **The Extrude card** said New Body for a cut waiting for Done. It now says "Subtract - Auto" and lists what it
  cuts, and agrees with the Result badge while you type a depth.
- **Projects keep each body exactly as saved.** A surface body, or one body made of separate pieces, could come back
  wrong or missing. A project whose bodies file is missing or damaged now opens, rebuilds its bodies from the History
  and tells you, instead of failing with "STEP import failed". A damaged file is kept beside it.
- **Long names** in the Items and History lists ran out of the panel. They now end in "…".
- **Slow to open after an update (macOS).** ShapeCraft could sit with no window while macOS waited for you to allow
  access to the Documents folder. The window now opens right away, says it's opening your projects folder, and tells
  you to choose Allow. If access was turned down, it says where to turn it back on.
- **Scripts and agents.** A command sent over the control channel or MCP while a modeling tool was open left that
  tool's handles and hint on screen. The tool now closes first, keeping what it already applied.

## 0.5.3-alpha

Fixed:
- A sketch drawn on the ground over a part's top face, then pulled into the part, made a separate body. A shape
  that lies wholly on a face now cuts when pushed in and joins when pulled out, just like one sketched on that
  face. Only partly on the face still makes a new body. The Result badge and the step's card show the same choice.
- Escape inside a sketch now steps back one layer at a time: it puts down the tool, then clears the selection,
  then leaves the sketch. With nothing drawn yet, Escape leaves right away.
- New projects opened a bit too close and slightly turned, so the same clicks made smaller parts than people
  expect. The starting view now looks straight down the diagonal from a little farther back.
- Clicking the middle of a cylinder's wall could select the far side of its bottom edge, hidden behind the wall.
- Selecting a round face (a cylinder's wall, a hole) shows its radius at the bottom, next to "1 face".

## 0.5.2-alpha

Fixed:
- While the first-run questions (device, navigation style) were open, keyboard shortcuts still reached the model
  behind them, so ⌘V or a tool key changed a project you couldn't see. They now wait until you answer or skip.
- The Help menu follows the familiar order: Help, then shortcuts and search, then Get Started and Tutorials (which
  now open those pages of the home screen), then reporting a problem, release notes and updates.

## 0.5.1-alpha

New:
- Edit ▸ Copy and Paste (⌘C / ⌘V): copy bodies or construction planes and paste them in place as separate,
  selected copies, ready to move. Text fields still copy and paste text as before.
- Export ▸ Slicer lists the slicers you actually have installed (Bambu Studio, OrcaSlicer, PrusaSlicer, Snapmaker
  Orca, UltiMaker Cura, Creality Print, ElegooSlicer), plus your default app for 3MF files, and remembers your pick.
- The Help menu has the three tutorials, the website, release notes and a link for reporting a problem or idea.
- Tool types you pick (Rectangle ▸ 3 Points, Fillet ▸ G2 and the rest) stay picked in your next project and after
  a restart.

Fixed:
- Pulling a round profile showed a fence of thin lines up its side while the preview caught up; it now shows a
  smooth tinted wall, with lines only up real corners.

For scripts and agents:
- `ui.edit {action: copy|paste}` runs Edit ▸ Copy / Paste.

## 0.5.0-alpha

New:
- The first launch asks a second question after the device: which app's navigation feels like home. Your existing
  install asks it once too. All twelve navigation presets now fit in the Navigation Presets window (the last three
  were cut off).

Fixed:
- A cut made from a plane that isn't on a body goes into the bodies it really runs into. It used to cut the oldest
  body whose bounding box it touched, so a logo pushed into an inset panel cut the shell around it instead.

For scripts and agents:
- `sketch` returns its plane (origin, u and v axes, normal) and takes `x_dir` to aim the u axis.
- `inspect` gives each region its hole count and the region it sits inside (letters' counters, nested rings), and
  narrows to one `body` or `sketch`, with `faces: false` to leave out face lists.
- `"look": false` keeps the open app's camera still when a script starts a sketch. `visual_settings` says that
  environments show in Visualize.
- docs/mcp.md: a one-line setup for agent tools, the sketch axis table, and conventions that used to need testing.

## 0.4.3-alpha

Fixed (found by updating real installs on all three systems):
- Two copies of ShapeCraft on one computer (an installed one and a portable one) no longer share their update folder,
  so one copy's update can't clear away the other's download.
- When an update can't be installed, ShapeCraft says why the next time it starts and tries again; with Update and
  Reopen it still reopens, on the version you had.

## 0.4.2-alpha

Fixed:
- Help ▸ What's New lists the newest features, as the home screen's cards do (it showed made-up entries).
- Windows: updates find the folder ShapeCraft runs from in its plain form, so the portable zip's files are replaced
  cleanly.
- Release builds: macOS binaries leave room for the bundle's library paths (the Intel build couldn't be packaged), and
  the Windows build uses Microsoft's linker.

## 0.4.1-alpha

The first public release.

New (from 0.4.0, which was tagged but never published):
- ShapeCraft keeps itself up to date: it checks for a new version when it starts and once a day, downloads it in the
  background, and installs it when you close ShapeCraft (it asks first, or always, your choice).
- Help ▸ Check for Updates…, and an Updates section in Preferences ▸ ShapeCraft.
- Downloads for macOS (Apple silicon and Intel), Windows (installer and portable zip) and Linux (AppImage and
  tar.gz), each with OpenCASCADE inside, and `SHA256SUMS.txt` to check them.

Fixed:
- The release builds on Linux (a C++ conversion GCC refused) and Windows (the linker).

## 0.4.0-alpha

New:
- ShapeCraft keeps itself up to date. It checks for a new version when it starts and once a day, downloads it in the
  background, and installs it when you close ShapeCraft (it asks first, or always, your choice). A quiet note in the
  bottom-right corner shows the download and offers Restart; its card has the release notes and Skip This Version.
- Help ▸ Check for Updates…, and an Updates section in Preferences ▸ ShapeCraft: check now, automatic checks and
  downloads on or off, and what closing does with a downloaded update.

Changed:
- Download names follow one pattern on every system (`shapecraft-0.4.0-windows-x64-setup.exe`, …), with
  `SHA256SUMS.txt` beside them. The Linux download is a `.tar.gz`.
- Linux: `install.sh` leaves a copy of itself with the app, so `~/.local/lib/shapecraft/install.sh --uninstall`
  works after the download folder is gone.

## 0.3.1-alpha

Fixed (found by building the same parts by hand in both apps, side by side):
- Offset Face shows its distance type again: "Total ⌄" with the part's thickness through the point you picked.
- Offset Face on a round face reads "Radius ⌄" and "R…", with its dashed line running in to the axis; typing a
  radius sets it, for shafts and holes alike.
- The value pill keeps clear of the type pill however long the number is.
- Extrude picked inside a sketch leaves the sketch, as the reference does: the idle column with Extrude lit below
  it, and Cancel at the bottom of the view.
- An edge or corner of the view cube turns to an orthographic view, as its faces do; orbiting goes back to
  perspective.
- "Normal to Sketch" and "Zoom to Selection" are readable in the light theme (they were white on white).

## 0.3.0-alpha

New:
- In-app tutorials: Model a Phone Stand, Model a Pencil Cup and Model a Key Tag, about 7 minutes each. Each step
  starts from its own scene, shows only the tools it needs, moves its instruction on as you work, and lights Continue
  once its goal is met; a picture of where the step is headed waits in the corner.
- Get Started and Tutorials pages on the home screen.
- What's new on the home screen: a card for each new feature, naming the version that added it.
- Drag the view cube to orbit the view.
- Drag a material from Visualization's list onto a body to give it that material.

Changed and fixed:
- The home screen follows the reference's colours and spacing: white title strip in a focused window, greyed when it
  isn't; the selected row turns blue while the sidebar has focus; a Show Projects Folder button where the reference
  has its account button.
- Default View (⌘1) and opening a file frame the model, small parts included.
- Hovered faces lighten as much as the reference's; rounded faces catch a faint highlight.
- Redrawn icons: Display Modes, Screenshot, History, Sketch, Insert, Tools, Visualize.
- The short line under History shows only with a selection or while sketching.
- The ground grid stays up while choosing a sketch plane in a project that already has sketches.
- Sketch-only projects get readable thumbnails on light cards.
- View animations take 0.33 s, as measured.

## 0.2.0-alpha

New:
- Parameter Cards: Fillet (with Curvature), Split Body (with Keep Originals); Show on Tool Start / History Edit;
  cards can be dragged.
- Fillet curvature profile slider; constant-chord fillets where the face angle varies.
- Link badge on Move and Rotate Around Axis copies; unlinked copies as their own History step.
- Eleven interface languages (toolbar, sidebars, cards).
- F cycles a running Fillet between Radius and Chordal; O cycles Offset Edge between Single and Chain.

## 0.1.0-alpha

The first alpha, as a Linux bundle: modeling, sketching with constraints, History, Visualization, Drawings,
STEP/STL/3MF/OBJ/glTF/DWG/DXF export, .shapr import and export, the control channel and the MCP server.
