# Why the "party" bench scene runs at about 40 fps (2026-12-17)

`ffxii-dev bench` with the default preset (Golmore, save 029, FrameLimit 120) reported about 40 fps on
every build, old ones included, on a 24-core PC with an RTX 4090 at low machine load.

## What it is not

- **Not the game's CPU work.** `hotprof` during the slow stretch: the game thread was busy 0.2% of its
  samples, the render thread 3.6%, and no lifted function stood out. Both threads spend the frame
  waiting.
- **Not the GPU's capacity.** `nvidia-smi` showed the 4090 at 50% use, in P0, with other test games on it.
- **Not the bench's polling.** The old sampler sent `ping` in a tight loop. That kept the dev-server thread
  65% busy and the client on a full core, so it was replaced (below), but the same scene still ran
  37-40 fps with the new sampler.
- **Not VSync in the save.** The base data has `VSync=On`, windowed. A run with `--ini VSync=Off` was
  made while six other sessions' games ran and measured only about 10 fps, so it says nothing either way.

## What the logs show

The frame limiter reports two frame bodies per present (`frames per present 0/1/2/3+: 0/0/200/0`), about
40 presents and 80 bodies a second. The same scene ran 113-120 fps for a few seconds right after the
warp, and fell to 36-40 fps once the camera settled. Each further hidden game running at the same time
lowered it again (10 fps with six others).

## Working conclusion

The wait is in presentation on the hidden test desktop, shared by every hidden game, not in the
recomp. Earlier field runs on the same desktop held 120 fps (`win-sp120h.log`) when no other game ran.
Next check, at a quiet moment with no other game running: the same bench with `FFXII_FLIP=0` (the game's
own swap chain) and with `--res 1920x1080`, plus the time spent inside Present (SwARc `dxgi` swap chain).
Until then, compare bench numbers only between runs made together, and note how many other games ran.

## Change made

The dev port's `ftimes <from>` returns the steady-clock time of every frame since `<from>` (noted by the
game in microseconds, ring of 16,384 frames, `src/dev_server.cpp`). `bench` reads it every 50 ms instead
of polling `ping`, so frame times come from the game and the measurement costs almost nothing. Builds
without `ftimes` fall back to the old loop.
