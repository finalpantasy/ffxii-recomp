# Replacement water shader (2026-12-18)

SwARc 0164 (`platforms/win32/src/win32/water_fx.cpp`) replaces the map water pixel shader at creation
time and swaps them in at `PSSetShader`. Config > Graphics Settings > Water Shader has three
choices: Minimum (retail Low), High (retail High, original shaders) and Maximum (High with the
replacements). The game setting stays Low/High; the replacement is ini `EnhancedWater` (default
on) and `--water-fx on|off`. F6 toggles while running (not saved).

## Map water (`sh-2-3156dd1b92cfa480`)
The original only bends a scene copy (t0 WaterBgTex) by two scrolling normal maps (t1), with a
depth-aware refraction factor from t2 (packed RGB depth). It has no reflection or specular. The
replacement keeps that refraction exactly and adds absorption with water thickness, sun glints
with Fresnel, a screen-space shimmer, caustics on the bed, shore foam and a swash line that runs
up the beach. Steep surfaces (geometric normal from depth) keep the original look. Effects
fade out by `WATER_FADE` (90) units of view depth: a far sea is often a separate mesh drawn the
original way, and without the fade there is a seam (Phon Coast, fon_a01).

## Waterfalls (dropped)
The falls (Garamsythe waterway) are sheets drawn with PhyreEngine material shader 1D17EB292D873162.
Two attempts were dropped at the owner's call (2026-12-18): a hand port of that shader with
whitewater streaks, and particle splash, mist and foam built from the sheets' stream-output
geometry. The falls draw as in the original. `FFXII_D3D_SKIP_PS=1D17EB292D873162` removes the
sheets if they need to be found again.

Checked (hidden, muted): Phon Coast (`lanes/scenarios/beach`); the menu row's three choices and their log lines (wmenu).
Not checked: frame cost.
