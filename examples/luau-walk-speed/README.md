# Faster walking: not built

Blocked: the code that moves the player in the field has not been found.

- The actor speed fields (field actor +0x1A0 to +0x1A8, +0x6D4, current +0x150,
  written by 0x304850 and 0x2FDA60) can be forced to 12 from a hook; the player
  still covers the same distance in the same time.
- Writing the player's position (`[[0x2099D78]+0xB8]`) is overwritten before the
  next read, so a mod cannot add movement on top.
- A hardware write watch on that position and on actor +0xF0 recorded no hits
  while the player moved.

Next step for whoever takes it: find the integrator from the pad read towards
the camera-relative move, or from the Flee status (which doubles field speed),
whose multiplier read leads to the same place.
