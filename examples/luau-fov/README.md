# luau-fov: field of view scale

Widens or narrows the gameplay camera without touching menus, the map or other UI.
Edit `FOV_FIELD` (free play and battle, default 1.25) and `FOV_SCENE` (cutscenes and
dialog, default 1.0) at the top of `fov.luau`; both are clamped to 0.5 .. 1.5.

How it works: a hook on the per-frame camera update 0x3820C0 writes the fov offset float
at 0x2AEDF9C, which the game adds to the camera fov before it builds projection and culling
(the game never writes that float itself). Projection, culling and the camera copy all read
the same value, so they widen together.

Tested 2026-12-09 (hidden runs, installed mod folder): the log shows
`[mod luau-fov] fov: field x1.25 scene x1.00` and the fov reads 0.9817 rad (stock 0.7854);
same-spot field shots at 0.9, 1.25 and 1.5 show no edge gaps; a dialog at 1.25 rendered
normally; 0 FATAL. Not yet checked: a battle camera shot.
