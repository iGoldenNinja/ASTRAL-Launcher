# Private ASTRAL downtown measurement

Developer feature `larp/astral-benchmark` is excluded from regular builds. The run requires both `LARP_BENCH_ROUTE=downtown` and the dedicated `ASTRAL_BENCH_HOME`. The private host checks an exclusive marker, a pinned title and trainer, the disposable paths, NVIDIA first guard and one complete, independently copied save with its player and settings companions. It creates the game profile from scratch once. A stale destination, wrong title or untrusted configuration fails before flight. The runner verifies hashes separately and never passes a live save path.

This is a modified port from [LARP v1.4.0](https://github.com/larp-more-better/larp-more-better/tree/ebb48959a3fd4e74c106b553cb2f05758caab261), GPL-3.0. The downtown route in #1148 (ab6467f1) and lap accounting in #1252 (6b06a1ba) retain the original flight geometry and gap rules. ASTRAL uses the existing verified ViceHook script API because the stock trainer already owns the player handler. It adds private safety checks, native interval exports, work and camera measurements. Credit to ExzoTikStyle and the LARP and VIctory-xmem contributors. See upstream notices below.

Use one warm lap, then two scored laps. Report native present intervals only. Compare the same lap ordinal across arms because the camera sweep spans lap boundaries. A generated display frame is never a second sample. Retain incomplete runs and exclusions. The host needs no additional fences, graphics waits or forced cache emptying. The runner uses fresh profile copies and matching cache content for both arms. Do not distribute local fixtures, binaries from the package, trainer copies, personal progress or logs.

## Credits

ExzoTikStyle wrote the route for this project, after the `bench_route.rs` of
VIctory-xmem (GPL-3.0). The native ids and argument layouts follow the NativeDB
carried by ViceHook's `sdk/inc/natives.h`, licensed under
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/); only the ids used
here were taken, written as Rust constants. The script hook, the guard, the
choice of the thread and the making of the car follow
[ViceHook](https://github.com/0x000NULL/vicehook), the flight its menu's
`flybench`, under this licence:

> MIT License
>
> Copyright (c) 2026 Ethan Aldrich
>
> Permission is hereby granted, free of charge, to any person obtaining a copy
> of this software and associated documentation files (the "Software"), to deal
> in the Software without restriction, including without limitation the rights
> to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
> copies of the Software, and to permit persons to whom the Software is
> furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all
> copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
> IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
> FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
> AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
> LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
> OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
> SOFTWARE.
