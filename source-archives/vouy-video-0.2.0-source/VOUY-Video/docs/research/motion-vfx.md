# Motion design, VFX, compositing and audio post

Research for V-O-U-Y VIDEO. Written 23 December 2026.

## How to read the source marks

- **[P]** Primary source opened and read for this document. In practice this means a specification or source code on GitHub or a package registry.
- **[S]** An official page appeared in web search and only its search excerpt was read. The page itself could not be opened: this session's network blocks `helpx.adobe.com`, `itu.int`, `w3.org` and, by the same rule, most vendor sites.
- **[T]** Third party source (press, forum, tutorial). Not official.
- **[U]** Unverified. From general knowledge, or no source found. Check before relying on it.
- **[C]** Computed here with a short script, from the formulas in this document.
- **[D]** A design proposal for VOUY. Not a claim about another product.

---

## 1. Product profiles

### 1.1 Adobe After Effects

**State.** 27.0 shipped in November 2026 and a 27.0.1 fix release followed in December [S]. 27.0 adds an Assistant panel that can organise a project and write, explain and fix expressions. It adds a Contour Paint effect, layers as 3D material sources, and three audio effects (Distortion, Compressor, Gate) [S]. Many Assistant actions use generative credits [T]. It is rental only, on Windows 11 and macOS 15 or later [T]. 26.3 (June 2026) added variable font axis animation, depth of field in the Advanced 3D renderer and a faster mask tracker [S].

**Graph editor.**
- Two graphs exist. The value graph plots value over time. The speed graph plots rate of change over time.
- Every keyframe side has two numbers: speed and influence. The scripting reference defines influence in the range 0.1 to 100 percent, and speed in units per second of the property [P].
- Easy Ease sets speed 0 and influence 33.33 percent on both sides [T, a mirror of the Adobe manual].
- Spatial properties (Position, Anchor Point) have one temporal ease along the path. Scale needs one ease per dimension [P].
- Roving keyframes keep their place on the path but let the program choose their time, so speed stays even. They exist only for spatial properties [T, manual mirror]. The first and last keyframes cannot rove.
- Splitting Position into X, Y and Z is needed to edit each axis as a value curve [U].

**Motion path.** The path shape comes from spatial interpolation (Linear, Bezier, Auto Bezier). The timing comes from temporal interpolation. These are two separate sets of handles [S]. Auto-orient turns a layer to follow its path [U for the exact menu].

**Expressions.** The language is based on standard JavaScript [S]. Useful core set, all read from the community reference [P]: `linear(t, tMin, tMax, v1, v2)`, `ease(...)`, `loopIn/loopOut(type, numKeyframes)`, `loopInDuration/loopOutDuration`, `key(i)`, `velocity`, `speed`, `numKeys`. `ease` has zero velocity at both ends [P]. `wiggle(freq, amp, octaves=1, amp_mult=0.5, t=time)` [T]. `loopIn("continue") + loopOut("continue") - value` is the documented idiom for extending both ends [P].

**2.5D camera.** Angle of view comes from Focal Length, Film Size and Zoom together. The default preset is 50 mm, modelled on a 35 mm camera. Depth of field uses Focus Distance, Aperture, F-Stop and Blur Level. Aperture and F-Stop update each other [S].

**Text animators.** An animator holds properties (position, scale, opacity, tracking and so on) and one or more selectors. A selector gives each unit a weight. The Range Selector has Start, End, Offset, Based On (Characters, Characters Excluding Spaces, Words, Lines) and Shape (Square, Ramp Up, Ramp Down, Triangle, Round, Smooth), plus Ease High and Ease Low [T]. An Expression Selector exposes `textIndex`, `textTotal` and `selectorValue` [T for `textTotal`, U for the rest].

**Tracking.** A track point has a feature region, a search region and an attach point. Position stabilise needs one point. Perspective corner pin needs four [S]. The 3D Camera Tracker offers best-fit planes from chosen points as attach targets [S].

### 1.2 Blender (Video Sequencer and Compositor)

**State.** 5.1 shipped in March 2026. 5.2 LTS shipped in July 2026 [S, T].

**What 5.2 LTS changed, from the developer release notes [S].**
- A new Compositor effect strip takes zero, one or two inputs and runs a compositor node tree. This makes custom generators, effects and transitions possible inside the sequencer.
- Compositor strip modifiers accept arbitrary inputs, including menus and panels. Node tree assets appear in the Add menu.
- Compositor modifiers and effects can use the GPU, each on its own.
- Text strips have style presets: Subtitles, Main Title, Corner Title.
- Scopes support HDR and wide gamut.
- 5.1 added a Sequencer Strip Info node, so a node tree can read strip start and end times [T].

This is the closest match to what VOUY wants: a timeline that hosts node trees as effects and as transitions.

**Graph editor.** Handle types are Free, Aligned, Vector, Auto and Auto Clamped. Auto Clamped prevents overshoot. Vector makes straight segments. The easing set is the Robert Penner equations, with Back, Bounce and Elastic [S]. Source code confirms two behaviours worth copying [P]:
- `BKE_fcurve_correct_bezpart` shortens a handle in proportion if it reaches past the neighbouring key. This keeps time single valued.
- The curve is evaluated by solving the cubic for time, then evaluating value.

**Keying node.** Controls: Pre Blur (chroma only), Screen Balance, Despill Factor and Balance, Edge Kernel, Clip Black, Clip White, Dilate or Erode, Feather, Post Blur, plus Garbage and Core mattes [S, and P for the code]. The matte maths is in section 3.6.

**Licence.** GPL-2.0-or-later in the files read [P]. That can be combined with an AGPL-3.0-or-later work under GPLv3 section 13 [U, needs a licence review]. Ideas and formulas are free to use. Copied code needs notices kept.

### 1.3 DaVinci Resolve: Fusion

**State.** Resolve 21 was released in June 2026, 21.1 in September 2026, and 21.2 later. The free version stays. Studio costs 295 US dollars [T]. Resolve 21 added Krokodove, more than 70 motion graphics tools, and 21.1 added over 25 more [T]. A Fairlight Animator modifier links animation to the audio engine [T].

**UX facts.**
- Node based, not layer based [T, manual mirror]. Clips enter at MediaIn and leave at MediaOut.
- It has separate Keyframes and Spline editors. Selected keys have Ease In and Ease Out number fields. Shift+S smooths [T].
- Merge has a background, a foreground and an effect mask input [U for exact names].
- Particle chain: `pEmitter -> pRender -> Merge -> MediaOut`. `pEmitter` makes particles but no image. Force nodes such as `pDirectionalForce`, `pTurbulence` and `pBounce` sit between emitter and render [T].
- Emitter groups: Region, Style, Number, Lifespan, Velocity, spread. Two emitters with the same settings and same random seed make exactly the same particles [T, manual mirror]. VOUY must keep that property.
- Delta Keyer is the main green screen tool. A clean plate feeds it to handle uneven screens [T for the keyer, U for the clean plate detail].

### 1.4 DaVinci Resolve: Color page

- Primaries: Lift, Gamma, Gain, Offset, as wheels or bars. Log wheels act on tighter shadow, midtone and highlight ranges [S].
- Qualifiers make a selection by hue, saturation and luminance. Curves include soft clip, a gentle roll-off at both ends [S].
- Scopes: waveform, parade, vectorscope, histogram [S].
- The exact formulas behind Resolve's wheels are not published. Section 3.4 gives open formulas instead.

### 1.5 DaVinci Resolve: Fairlight

- Mixer strips for tracks and buses. Loudness metering covers many standards and shows history [S, T].
- Track ducker plug-in: takes one or more dialogue tracks as the control signal and lowers a target track [S].
- Voice Isolation is a Studio feature. Voice isolation, dialogue leveler, pitch, speed and EQ are non-destructive per clip [T].
- ADR tools are built in [S].

### 1.6 Cavalry

- Canva bought Cavalry in February 2026 and made the full version free for individuals on 16 April 2026 [S, T]. A Canva account is needed. Windows and macOS only [T]. No Linux build was found.
- Procedural 2D. Shapes, Behaviours, Utilities and Duplicators connect by attribute.
- Falloffs limit the strength of most Behaviours. Shape types: Circle, Rectangle, Linear, Sweep, Shape. A graph controls the drop [S].
- Range Falloff does the same by item index instead of by shape. Its Offset can loop [S].
- A graph attribute point toggles between linear and bezier with Option or Alt click. Points have typed Position and Value boxes [S].

**Lesson.** "Weight per item, then multiply" is one idea used by text selectors, falloffs and staggered duplicates. VOUY should build it once (section 3.10).

### 1.7 Rive

- Real-time interactive animation. State machines drive playback at runtime.
- Data binding is the newer system. Inputs can only drive state machine transitions. Data binding can drive most editor elements and transitions. Old files keep working [S].
- Scripting uses Luau. It was announced live on 13 January 2026, though the features page still says early access [S].
- Pricing: the free plan exports `.riv` with a Rive splash screen according to the pricing docs. An older Rive blog post says exports moved to paid plans [S]. Third party trackers list Cadet at 9, Voyager at 32 and Enterprise at 120 US dollars per seat per month [T]. Treat all of these as unverified.

**Lesson for VOUY.** Expose template parameters as a typed, bindable set (text, colour, number, image). That is what makes a title or lower third reusable, and it maps directly to MCP tool arguments.

### 1.8 Nuke basics

- 17.0 (February 2026) brought the USD 3D system out of beta and added native Gaussian splats. 17.1 (August 2026) added splat relighting and a GeoSequencer node [S].
- The default Merge operation is `over`: `A + B(1 - a)`. `matte` is `Aa + B(1 - a)` and expects unpremultiplied input. `plus` is `A + B` and can exceed 1.0. Most other operations expect premultiplied input [S].
- Input A is the foreground, input B the background. The stream passes through B [U].
- Any node can take a mask input. By default the merge is limited to non-black areas of the mask channel [S].

---

## 2. What to build, by area [D]

### 2.1 Graph editor
1. Store each key as `{time, value, in_handle, out_handle, interp, spatial_in, spatial_out, roving}`. Handles are offsets in (seconds, value units).
2. Show a value graph and a speed graph over the same data. The speed graph is a view, not a second store.
3. Handle modes: Free, Aligned, Vector, Auto, Auto Clamped. Default to Auto Clamped for value curves.
4. Clamp handles so that time stays monotone (section 3.3).
5. Presets: Linear, Hold, Ease (33.33 percent), Ease In, Ease Out, Overshoot, plus a cubic-bezier field with four numbers.
6. Show `speed` and `influence` as numbers for people who come from After Effects.
7. Must have: snap to frames, multi-select scaling, fit view, copy ease only, and a reference curve overlay.

### 2.2 Expressions
- Candidate engines on crates.io: `rquickjs` 0.15.0 (MIT) and `boa_engine` 0.22.0 (Unlicense or MIT) [P]. Binary size was not measured. Measure it against the 50 MB cap.
- Give scripts no file, network or clock access. Limit instructions and memory per call.
- An expression must be a pure function of `(time, value, project)`. Seed random numbers from `(layer id, property id, seed)`. Then frames can render in any order and be cached.
- Detect cycles in property references before rendering. On error, use the keyframed value and show the message.
- Support the After Effects names in section 1.1 first. That covers most shared snippets.

### 2.3 Node graph UX
- Keep layers as the default view. Show one clip's effect stack as a node chain on demand. Both views edit the same graph.
- Type the sockets: image, matte, number, colour, vector, particles. Colour the wires by type.
- Drop a node on a wire to insert it. Search to add. Bypass keeps the wire. View any node in viewer A or B.
- Cache by a hash of inputs, parameters and time.
- Concatenate transforms before filtering, so ten small moves cause one resample.

### 2.4 Transitions
- A transition is a node with inputs A, B and progress `p` in 0 to 1. Blender 5.2 proves this model works on a timeline.
- Dissolve in linear light and in gamma space look different. Offer both. Many editors dissolve in gamma space, so make that the match option [U].
- Wipe with softness: `m = smoothstep(d - s, d + s, x)`, where `d` runs from `-s` to `1 + s` so both ends are fully clean. `m` is the weight of A.
- Audio: equal power crossfade `gA = cos(p*pi/2)`, `gB = sin(p*pi/2)` for unrelated material. Use a linear crossfade for the same take.

### 2.5 Colour
- Working space: linear, 16-bit float, premultiplied, in a wide gamut. ACEScg (AP1) or linear Rec.2020 both work.
- Grade in a log space (ACEScct or DaVinci Intermediate) for wheels and log wheels. Blend, blur, scale and light in linear.
- Input transform, then working, then grade, then output transform. The output transform is a project setting.

### 2.6 Audio post
- Meters: momentary, short-term, integrated, loudness range, true peak. Reset and start or stop.
- Export presets carry a loudness target and a true peak limit (section 3.9).
- Ducker: sidechain from dialogue tracks, with threshold, depth, attack, hold and release.
- The `ebur128` crate 0.1.11 (MIT) [P] is an option. The maths in section 3.8 is short enough to own.

---

## 3. Reference maths

Conventions. `Cb` is the backdrop colour, `Cs` the source colour, both unpremultiplied. `ab`, `as` are alphas. Capitals in 3.1 follow the W3C text. `clamp01(x) = min(1, max(0, x))`. `log2`, `log10`, `ln` are explicit.

### 3.1 Compositing and blend modes

Source: W3C Compositing and Blending Level 1, editor's draft in `w3c/csswg-drafts` [P].

**General formula.**

```
Cs' = (1 - ab)*Cs + ab*B(Cb, Cs)          blend, only where backdrop exists
co  = as*Fa*Cs' + ab*Fb*Cb                premultiplied result
ao  = as*Fa + ab*Fb
Co  = co / ao   (0 if ao == 0)
```

**Source-over with blending, expanded, premultiplied inputs `cs = Cs*as`, `cb = Cb*ab`.**

```
co = (1 - ab)*cs + (1 - as)*cb + as*ab*B(cb/ab, cs/as)
ao = as + ab*(1 - as)
```

Layer opacity and mattes multiply `as` first.

**Porter Duff factors.**

| Operator | Fa | Fb |
|---|---|---|
| clear | 0 | 0 |
| copy | 1 | 0 |
| destination | 0 | 1 |
| source-over | 1 | 1 - as |
| destination-over | 1 - ab | 1 |
| source-in | ab | 0 |
| destination-in | 0 | as |
| source-out | 1 - ab | 0 |
| destination-out | 0 | 1 - as |
| source-atop | ab | 1 - as |
| destination-atop | 1 - ab | as |
| xor | 1 - ab | 1 - as |
| lighter (plus) | 1 | 1 |

An alpha matte on a layer is `source-in`. An inverted alpha matte is `source-out`. A luma matte first makes alpha from luma.

**Separable modes `B(Cb, Cs)`, per channel, from the W3C text.**

```
normal       Cs
multiply     Cb*Cs
screen       Cb + Cs - Cb*Cs
darken       min(Cb, Cs)
lighten      max(Cb, Cs)
difference   abs(Cb - Cs)
exclusion    Cb + Cs - 2*Cb*Cs
hard-light   Cs <= 0.5 ? multiply(Cb, 2*Cs) : screen(Cb, 2*Cs - 1)
overlay      hard-light with arguments swapped: hard-light(Cs, Cb)
             = Cb <= 0.5 ? 2*Cb*Cs : 1 - 2*(1 - Cb)*(1 - Cs)
color-dodge  Cb == 0 ? 0 : Cs == 1 ? 1 : min(1, Cb / (1 - Cs))
color-burn   Cb == 1 ? 1 : Cs == 0 ? 0 : 1 - min(1, (1 - Cb) / Cs)
soft-light   Cs <= 0.5 ? Cb - (1 - 2*Cs)*Cb*(1 - Cb)
                       : Cb + (2*Cs - 1)*(D(Cb) - Cb)
             D(x) = x <= 0.25 ? ((16*x - 12)*x + 4)*x : sqrt(x)
```

**Common modes that are not in the W3C text.** These are the usual definitions [U against Adobe]. The FFmpeg source has the same shapes for most of them [P].

```
linear-dodge (add)  min(1, Cb + Cs)
linear-burn         max(0, Cb + Cs - 1)
linear-light        clamp01(Cb + 2*Cs - 1)
vivid-light         Cs < 0.5 ? color-burn(Cb, 2*Cs) : color-dodge(Cb, 2*Cs - 1)
pin-light           Cs < 0.5 ? min(Cb, 2*Cs) : max(Cb, 2*Cs - 1)
hard-mix            Cb + Cs >= 1 ? 1 : 0
subtract            max(0, Cb - Cs)
divide              Cs == 0 ? 1 : min(1, Cb / Cs)
darker-color        whole pixel with lower Lum
lighter-color       whole pixel with higher Lum
```

**Non-separable modes, W3C.**

```
Lum(C) = 0.3*R + 0.59*G + 0.11*B
Sat(C) = max(R,G,B) - min(R,G,B)

ClipColor(C):
  L = Lum(C); n = min(R,G,B); x = max(R,G,B)
  if n < 0: C = L + (C - L)*L / (L - n)
  if x > 1: C = L + (C - L)*(1 - L) / (x - L)

SetLum(C, l): C = C + (l - Lum(C)); return ClipColor(C)

SetSat(C, s):                      sort channels into min, mid, max
  if Cmax > Cmin: Cmid = (Cmid - Cmin)*s / (Cmax - Cmin); Cmax = s
  else:           Cmid = Cmax = 0
  Cmin = 0

hue         SetLum(SetSat(Cs, Sat(Cb)), Lum(Cb))
saturation  SetLum(SetSat(Cb, Sat(Cs)), Lum(Cb))
color       SetLum(Cs, Lum(Cb))
luminosity  SetLum(Cb, Lum(Cs))
```

Compute `n` and `x` once, before either branch. `SetSat` in branch-free form is `(C - Cmin)*s/(Cmax - Cmin)`.

**Two traps.**
1. These modes assume display-referred values in 0 to 1. In scene linear, values pass 1 and `screen`, `dodge`, `soft-light` break. Convert to a display-encoded space for these modes, clamp, blend, and convert back. Keep `normal`, `add` and `multiply` in linear.
2. FFmpeg's `blend` filter does not match W3C order. In `blend_modes.c`, `A` is the first (top) input. `overlay` and `softlight` branch on `A`, so they treat the top input as the backdrop. `burn` and `dodge` treat the top input as the source. Its `softlight` is `A*A + 2*B*A*(1 - A)`, a different curve from W3C [P]. Do not use the filter as a stand-in for VOUY's own shader, or as a reference image, without mapping each mode.

### 3.2 Cubic bezier easing solve

A cubic-bezier ease has fixed ends (0,0) and (1,1) and handles `(x1,y1)`, `(x2,y2)`. `x1` and `x2` must be in 0 to 1. `y` is free, which allows overshoot.

```
cx = 3*x1;  bx = 3*(x2 - x1) - cx;  ax = 1 - cx - bx
cy = 3*y1;  by = 3*(y2 - y1) - cy;  ay = 1 - cy - by
X(u)  = ((ax*u + bx)*u + cx)*u
Y(u)  = ((ay*u + by)*u + cy)*u
X'(u) = (3*ax*u + 2*bx)*u + cx
```

Given time fraction `x`, find `u` with `X(u) = x`, then return `Y(u)`. Safeguarded Newton. It cannot leave the bracket and cannot divide by a flat slope:

```rust
pub fn ease(x1: f64, y1: f64, x2: f64, y2: f64, x: f64) -> f64 {
    if x <= 0.0 { return 0.0; }
    if x >= 1.0 { return 1.0; }
    let (cx, cy) = (3.0 * x1, 3.0 * y1);
    let (bx, by) = (3.0 * (x2 - x1) - cx, 3.0 * (y2 - y1) - cy);
    let (ax, ay) = (1.0 - cx - bx, 1.0 - cy - by);
    let (mut lo, mut hi, mut u) = (0.0f64, 1.0f64, x);
    for _ in 0..64 {
        let e = ((ax * u + bx) * u + cx) * u - x;
        if e.abs() < 1e-9 { break; }
        if e > 0.0 { hi = u } else { lo = u }
        let d = (3.0 * ax * u + 2.0 * bx) * u + cx;
        let n = if d.abs() > 1e-6 { u - e / d } else { f64::NAN };
        u = if n > lo && n < hi { n } else { 0.5 * (lo + hi) };
    }
    ((ay * u + by) * u + cy) * u
}
```

A NaN candidate fails both comparisons, so a flat slope falls back to bisection.

**Test values [C].**

| Curve | x=0.1 | 0.25 | 0.5 | 0.75 | 0.9 |
|---|---|---|---|---|---|
| ease (.25,.1,.25,1) | 0.094796 | 0.408511 | 0.802403 | 0.960459 | 0.994316 |
| ease-in (.42,0,1,1) | 0.017027 | 0.093465 | 0.315357 | 0.621862 | 0.839428 |
| ease-out (0,0,.58,1) | 0.160572 | 0.378138 | 0.684643 | 0.906535 | 0.982973 |
| ease-in-out (.42,0,.58,1) | 0.019722 | 0.129162 | 0.5 | 0.870838 | 0.980278 |
| Easy Ease (1/3,0,2/3,1) | 0.028 | 0.15625 | 0.5 | 0.84375 | 0.972 |
| (1,0,0,1) | 0.003762 | 0.029725 | 0.5 | 0.970275 | 0.996238 |
| overshoot (.34,1.56,.64,1) | 0.403933 | 0.816289 | 1.087401 | 1.059647 | 1.012616 |

Easy Ease with 33.33 percent influence is exactly smoothstep, `3x^2 - 2x^3`. Its peak speed is 1.5 times the linear speed [C]. This is a good unit test and a fast path.

**Penner eases**, from Blender's `easing.cc` [P], normalised to `t` in 0 to 1:

```
back in      t*t*((s + 1)*t - s)                 s = 1.70158 is the usual default [U]
back out     u = t - 1; u*u*((s + 1)*u + s) + 1
back in-out  same with s*1.525 on each half
bounce out   t < 1/2.75:   7.5625*t^2
             t < 2/2.75:   7.5625*(t - 1.5/2.75)^2   + 0.75
             t < 2.5/2.75: 7.5625*(t - 2.25/2.75)^2  + 0.9375
             else:         7.5625*(t - 2.625/2.75)^2 + 0.984375
bounce in    1 - bounce_out(1 - t)
expo, sine, quad, cubic, quart, quint, circ: standard forms
```

**Spring** (damped harmonic, from 0 to 1, initial velocity 0) [D]:

```
w0 = sqrt(k/m);  z = c / (2*sqrt(k*m))
z < 1:  wd = w0*sqrt(1 - z*z)
        x(t) = 1 - exp(-z*w0*t) * (cos(wd*t) + (z*w0/wd)*sin(wd*t))
z = 1:  x(t) = 1 - exp(-w0*t) * (1 + w0*t)
```

Closed form, so any frame can be evaluated alone.

### 3.3 Keyframe segments, speed and influence

For keys `(t0,v0)` and `(t1,v1)`, `dt = t1 - t0`. Outgoing ease `(s0, i0)`. Incoming ease `(s1, i1)`. Speeds in units per second. Influences in percent.

```
P0 = (t0, v0)
P1 = (t0 + dt*i0/100,  v0 + s0*dt*i0/100)
P2 = (t1 - dt*i1/100,  v1 - s1*dt*i1/100)
P3 = (t1, v1)
```

This follows from the definition of speed as slope and influence as handle length. It is the mapping commonly used to export After Effects eases [U against Adobe's own code]. The inverse is `influence = 100*(P1.t - t0)/dt`, `speed = (P1.v - v0)/(P1.t - t0)`.

- To reuse the solver in 3.2, normalise: `x1 = i0/100`, `y1 = s0*dt*(i0/100)/(v1 - v0)`, and the same from the other end. If `v1 == v0`, evaluate the cubic in absolute units instead.
- **Speed graph value** at parameter `u` is `V'(u) / T'(u)`, where `V` and `T` are the value and time cubics. At an end with zero handle length use the linear slope.
- **Keep time monotone.** If a handle is longer than the segment in time, scale both its components by `dt/len`. This is Blender's rule [P].
- **Hold** returns `v0` until `t1`.

**Auto Clamped tangents** (monotone cubic, Fritsch-Butland weights, as in PCHIP) [D]. Blender's own auto handle code differs. Good for value curves and for colour curves:

```
h[k] = x[k+1] - x[k];  d[k] = (y[k+1] - y[k]) / h[k]
interior m[k]: if d[k-1]*d[k] <= 0: 0
               else: w1 = 2*h[k] + h[k-1];  w2 = h[k] + 2*h[k-1]
                     m[k] = (w1 + w2) / (w1/d[k-1] + w2/d[k])
ends: m[0] = d[0]; m[n-1] = d[n-2]
bezier handles: (x[k] +- h/3, y[k] +- m[k]*h/3)
```

**Spatial paths.** Position keys have a 2D or 3D bezier with their own spatial handles. The temporal ease gives a distance fraction `q`, not the bezier parameter.

1. Build an arc length table: sample the path at 64 or more points, and store cumulative length `S(u)`.
2. Look up `u` for `S = q * S_total` by binary search plus linear interpolation.
3. Position is `P(u)`. Auto-orient angle is `atan2(P'(u).y, P'(u).x)`. If `P'` is near zero, use the nearest non-zero tangent.
4. **Roving keys**: for roving key `k` between fixed keys `a` and `b`, the chain is one segment with total length `S_ab`. Its time is when the eased distance reaches `S_ak`.

### 3.4 Colour correction

**ASC CDL** (slope, offset, power, saturation). The safest interchange form:

```
out = clamp01(in*slope + offset) ^ power
L   = 0.2126*R + 0.7152*G + 0.0722*B
out = L + sat*(out - L)
```

**Lift, gamma, gain, form A.** Blender's compositor [P]. Defaults 1, 1, 1:

```
x   = (in - 1)*(2 - lift) + 1
x   = max(0, x*gain)
out = x ^ (1 / max(gamma, 1e-6))
```

**Lift, gamma, gain, offset, form B.** OpenColorIO "video" primary [P]. Defaults offset 0, lift 0, gamma 1, gain 1. `pB` is the black pivot (0) and `pW` the white pivot (1):

```
slope = (pW - pB) / (pW/gain + lift - pB)
x   = in + offset + lift
x   = (x - pB)*slope + pB
x   = sign(x - pB) * (abs(x - pB)/(pW - pB))^(1/gamma) * (pW - pB) + pB
out = saturation, then clamp
```

White stays put when lift moves. Black stays put when gain moves. The sign-preserving power keeps negative values safe. **Recommendation: use form B** [D]. Apply it in the grading log space or in display-encoded video, not in linear. Master and per-channel values combine as `lift = master + channel` and `gain = master*channel`.

**Log primary** (OCIO "log" style) [P]. Input is log encoded:

```
x   = in + brightness*6.25/1023
x   = (x - pivot)*contrast + pivot         pivot = 0.5 + 0.5*user_pivot
x   = gamma around black and white pivots, as in form B
```

**Linear primary** (OCIO "linear" style) [P]: `x = (in + offset) * 2^exposure`, then `sign(x)*pivot*(abs(x)/pivot)^contrast` with `pivot = 0.18 * 2^user_pivot`.

**Wheel puck to RGB** [D]. Puck angle `t`, radius `r` in 0 to 1, strength `k`:

```
R = r*cos(t - 0deg);  G = r*cos(t - 120deg);  B = r*cos(t - 240deg)
delta = k * (R, G, B)         sums to zero, so luma changes little
```

Lift and offset add `delta`. Gain and gamma multiply by `1 + delta`.

**Log wheels** (shadow, midtone, highlight bands) [D]. This is an open formula, not Resolve's. `y` is luma in log space, `lo` and `hi` are the range points (defaults 0.33 and 0.55), `f` is a softness (default 0.1):

```
wS = 1 - smoothstep(lo - f, lo + f, y)
wH = smoothstep(hi - f, hi + f, y)
wM = max(0, 1 - wS - wH)
out = in + wS*dS + wM*dM + wH*dH
smoothstep(a,b,x): t = clamp01((x - a)/(b - a)); return t*t*(3 - 2*t)
```

**White balance.** Do it as a chromatic adaptation, not as RGB gain. Bradford: `M = B^-1 * diag(LMS_dst / LMS_src) * B`, with

```
B = [ 0.8951  0.2664 -0.1614 ]
    [-0.7502  1.7135  0.0367 ]
    [ 0.0389 -0.0685  1.0296 ]
```

Blender's shader has the same matrix and a Planckian table for temperature and tint [P].

**Curves.** RGB and luma curves use the monotone cubic from 3.3. Bake to a 1024-entry table for the GPU, with linear extrapolation past the ends for HDR. Hue curves (hue vs hue, sat, luma) need a periodic curve: repeat the first and last points one period away before fitting.

**HSL qualifier** [D]. Work on display-encoded or log values.

```
hue distance  dh = abs(wrap(h - hc, -0.5, 0.5))
kh = 1 - smoothstep(wh, wh + sh, dh)
ks = smoothstep(sl - ss, sl, s) * (1 - smoothstep(su, su + ss, s))
kl = smoothstep(ll - ls, ll, l) * (1 - smoothstep(lu, lu + ls, l))
key = kh*ks*kl
```

Hue is noise at low saturation. Fade `kh` out as `s` goes to 0. Then clean the key with clip black, clip white, a denoise and a blur. `out = mix(in, graded, key)`.

**RGB to YCbCr, BT.709, full range.**

```
Y  = 0.2126*R + 0.7152*G + 0.0722*B
Cb = (B - Y) / 1.8556
Cr = (R - Y) / 1.5748
```

BT.2020 uses 0.2627, 0.6780, 0.0593 and divisors 1.8814 and 1.4746. BT.601 uses 0.299, 0.587, 0.114 and 1.772, 1.402. Limited range 8 bit: `16 + 219*Y`, `128 + 224*C`. Inputs are the gamma-encoded values.

**Scopes.**
- Waveform: for each column, a 2D count of `Y`. Parade: the same for R, G and B side by side. Show counts as `1 - exp(-k*n)`, so single pixels stay visible.
- Vectorscope: plot `(Cb, Cr)` with Cb to the right and Cr up.
- Compute scopes on the GPU from a half resolution frame. Read them after the output transform. HDR scopes need a PQ nits scale.

Vectorscope box targets for 75 percent BT.709 bars [C]:

| Bar | Y | Cb | Cr | Angle | Radius |
|---|---|---|---|---|---|
| Red | 0.1595 | -0.0859 | 0.3750 | 102.9 | 0.3847 |
| Magenta | 0.2136 | 0.2891 | 0.3406 | 49.7 | 0.4467 |
| Blue | 0.0542 | 0.3750 | -0.0344 | 354.8 | 0.3766 |
| Cyan | 0.5906 | 0.0859 | -0.3750 | 282.9 | 0.3847 |
| Green | 0.5364 | -0.2891 | -0.3406 | 229.7 | 0.4467 |
| Yellow | 0.6958 | -0.3750 | 0.0344 | 174.8 | 0.3766 |

The skin tone line is near 123 degrees on this plot [U].

### 3.5 Transfer functions and matrices

**BT.709 OETF.** `L < 0.018 ? 4.5*L : 1.099*L^0.45 - 0.099`. Displays use BT.1886, which for zero black is `L = V^2.4`. For editing Rec.709 material, decode with 2.4 so the round trip through the display is neutral [D].

**sRGB.** `L <= 0.0031308 ? 12.92*L : 1.055*L^(1/2.4) - 0.055`.

**PQ, SMPTE ST 2084** [P, constants from `colour-science`]:

```
m1 = 2610/16384   = 0.1593017578125
m2 = 2523/4096*128 = 78.84375
c1 = 3424/4096    = 0.8359375       ( = c3 - c2 + 1 )
c2 = 2413/4096*32 = 18.8515625
c3 = 2392/4096*32 = 18.6875

encode, L in cd/m2:   y = (L/10000)^m1
                      E = ((c1 + c2*y) / (1 + c3*y))^m2
decode, E in 0..1:    p = E^(1/m2)
                      L = 10000 * (max(p - c1, 0) / (c2 - c3*p))^(1/m1)
```

Test values [C]. The 10-bit column is limited range, `64 + 876*E`:

| cd/m2 | E | 10-bit |
|---|---|---|
| 1 | 0.149946 | 195 |
| 10 | 0.299699 | 327 |
| 100 | 0.508078 | 509 |
| 203 | 0.580689 | 573 |
| 1000 | 0.751827 | 723 |
| 4000 | 0.902572 | 855 |
| 10000 | 1.0 | 940 |

**HLG, BT.2100** [P for the constants and OOTF]:

```
a = 0.17883277;  b = 1 - 4a = 0.28466892;  c = 0.5 - a*ln(4a) = 0.55991073
OETF, E in 0..1 scene linear:
  E' = E <= 1/12 ? sqrt(3*E) : a*ln(12*E - b) + c
inverse OETF:
  E  = E' <= 0.5 ? E'^2/3 : (exp((E' - c)/a) + b)/12
OOTF:
  Ys = 0.2627*R + 0.6780*G + 0.0593*B
  Fd = Lw * Ys^(gamma - 1) * E         per channel, all channels share Ys
  gamma = 1.2 + 0.42*log10(Lw/1000)    1.2 at 1000 cd/m2
black lift for display black Lb:
  beta = sqrt(3*(Lb/Lw)^(1/gamma)),  E' <- max(0, (1 - beta)*E' + beta)
```

Test values [C]: OETF(0.18) = 0.672358. OETF(0.265) = 0.750028. OETF(1) = 1. A 0.75 grey on a 1000 cd/m2 display gives 203.15 cd/m2.

**Reference white.** Report BT.2408 puts HDR Reference White and graphics white at 203 cd/m2, which is 58 percent PQ and 75 percent HLG. Edition 9 is dated March 2026 [S]. The numbers above agree [C]. So an SDR title in an HDR timeline should map SDR 1.0 to 203 cd/m2, not to peak.

**HDR to SDR.** Do not clip. Tone map luminance or max RGB, scale RGB by the ratio, then gamut map. The ACES 2 curve below is a good, documented choice.

**Camera and working logs** [P, `colour-science`]:

```
ACEScct (AP1):  x <= 0.0078125 ? 10.5402377416545*x + 0.0729055341958355
                               : (log2(x) + 9.72)/17.52
DaVinci Intermediate:  x <= 0.00262409 ? 10.44426855*x
                               : 0.07329248*(log2(x + 0.0075) + 7)
ARRI LogC3, EI 800:    x > 0.010591 ? 0.247190*log10(5.555556*x + 0.052272) + 0.385537
                               : 5.367655*x + 0.092809
ARRI LogC4:  a = (2^18 - 16)/117.45;  b = 928/1023;  c = 95/1023
             s = 7*ln(2)*2^(7 - 14*c/b)/(a*b);  t = (2^(14*(-c/b) + 6) - 64)/a
             x >= t ? (log2(a*x + 64) - 6)/14*b + c : (x - t)/s
Sony S-Log3: x >= 0.01125 ? (420 + 261.5*log10((x + 0.01)/0.19))/1023
                          : (x*(171.2102946929 - 95)/0.01125 + 95)/1023
```

| Curve | 0 | 0.18 grey | 1.0 |
|---|---|---|---|
| ACEScct | 0.072906 | 0.413588 | 0.554795 |
| DaVinci Intermediate | 0 | 0.336043 | 0.513837 |
| LogC3 EI 800 | 0.092809 | 0.391007 | 0.570632 |
| LogC4 | 0.092864 | 0.278396 | 0.427519 |
| S-Log3 | 0.092864 | 0.410557 | 0.596027 |

All values computed here [C]. S-Log3 is code value / 1023.

**Matrices** [C], from primaries, with Bradford where the white point changes. Rows are output channels.

```
Rec.709 -> Rec.2020            Rec.2020 -> Rec.709
 0.627404 0.329283 0.043313     1.660491 -0.587641 -0.072850
 0.069097 0.919540 0.011362    -0.124550  1.132900 -0.008349
 0.016391 0.088013 0.895595    -0.018151 -0.100579  1.118730

Rec.709 -> ACEScg (AP1)        ACEScg -> Rec.709
 0.613097 0.339523 0.047379     1.705051 -0.621792 -0.083259
 0.070194 0.916354 0.013452    -0.130256  1.140805 -0.010548
 0.020616 0.109570 0.869815    -0.024003 -0.128969  1.152972

P3-D65 -> Rec.709
 1.224940 -0.224940 0.000000
-0.042057  1.042057 0.000000
-0.019638 -0.078636 1.098274
```

Use linear values. AP1 luminance weights are 0.272229, 0.674082, 0.053690.

**ACES 2.0 output transform.** It works in JMh, a space from a simplified Hellwig 2022 colour appearance model. Steps: tone scale on J, chroma compression on M, gamut compression on J and M [S]. ACES 1 applied tone mapping per RGB channel instead [S]. The full transform is long. Bake it to a 3D LUT with a log shaper, or port it from OpenColorIO. The tone scale is short [P, `aces-core`, Apache-2.0]:

```
n = peak nits;  g = 1.15;  t1 = 0.04;  wg = 0.14
r_hit = 128 + 768*ln(n/100)/ln(100)
m0 = n/100;  m1 = 0.5*(m0 + sqrt(m0*(m0 + 4*t1)))
u  = ((r_hit/m1)/((r_hit/m1) + 1))^g;  m = m1/u
ct = 0.10013*(1 + wg*log2(n/100))
gi = 0.5*(ct + sqrt(ct*(ct + 4*t1)));  k = (gi/m)^(1/g)
g2 = -(m1*k)/(k - 1);  w2 = 0.18/g2;  s2 = w2*m1
u2 = ((r_hit/m1)/((r_hit/m1) + w2))^g;  m2 = m1/u2

f(x) = m2*(max(0,x)/(x + s2))^g
nits = 100 * max(0, f*f/(f + t1))
```

| Peak | s2 | m2 | 0.18 | 1.0 | 4.0 | 16 |
|---|---|---|---|---|---|---|
| 100 | 0.91986 | 1.04710 | 10.000 | 45.757 | 78.715 | 94.348 |
| 1000 | 5.89593 | 10.17291 | 14.512 | 106.564 | 354.998 | 705.217 |
| 4000 | 18.18527 | 41.16872 | 16.824 | 133.883 | 570.094 | 1715.463 |

Output is nits [C]. Applying this curve per channel is not the ACES 2 look. Label it as a simple tone map if used that way.

### 3.6 Keying

**A. YCbCr difference key** (fast, real-time default). Same family as FFmpeg `chromakey` and the OBS chroma key filter [P].

```
d     = distance((Cb,Cr), (Cbk,Crk))        average over a 3x3 box first
matte = clamp01((d - similarity) / max(smoothness, 1e-4))
OBS shapes it: matte = pow(matte, 1.5), and has a second ramp for spill
FFmpeg divides d by sqrt(2) * max code value, so its similarity is scaled down
```

Distances in BT.709 full range from a typical screen green (0.2, 0.7, 0.25) [C]: neutral grey 0.284, a skin tone (0.85, 0.6, 0.5) 0.370, pure blue 0.693. So a similarity near 0.10 to 0.15 with smoothness 0.10 is a sane start. Run a small chroma blur first, because 4:2:0 chroma has blocky edges. Blur chroma only, not luma.

**B. Colour difference key** (better hair and glass). Blender's Keying node [P]. `p` is the key's largest channel. `q`, `r` are the other two. `b` is Screen Balance (0.5):

```
sat(C) = (C[p] - w) * abs(1 - w),   w = mix(C[q], C[r], b)
if min(R,G,B) > 1:          matte = 1        overexposed, not screen
elif sat(in) < 0:           matte = 1
elif sat(in) >= sat(key):   matte = 0
else:                       matte = 1 - sat(in)/sat(key)
```

The plain form, usually credited to Vlahos [U], is `matte = 1 - max(0, G - max(R,B)) / (Gk - max(Rk,Bk))`.

**C. Chroma angle key** (Blender Chroma Matte, from the book Video Demystified) [P]. Rotate CbCr so the key lies on +x. `fg = x - abs(y)/tan(max/2)`. If `fg > 0`, `alpha = 1 - fg/falloff`. If the angle is below `min/2`, `alpha = 0`.

**Matte finesse, in order.** Clip black and white: `clamp01((m - cb)/(cw - cb))`. Core matte: `max(m, core)`. Garbage matte: `m*(1 - garbage)`. Erode or dilate, then feather, then a light blur. Uneven screens need a clean plate: use the plate pixel as `key` for each pixel.

**Despill, green screen.** Swap G and B for blue.

```
limit  = average (R+B)/2,  or max(R,B),  or mix(R, B, balance)
spill  = max(0, G - limit)
G'     = G - amount*spill
R'     = R + amount*spill*kr;   B' = B + amount*spill*kb
```

- Blender's node: `map = factor*G - strength*limit`, applied when positive, with optional add-back scales [P].
- FFmpeg `despill`: `spill = max(0, G - (R*mix + B*(1 - mix)*(1 - expand)))`, then each channel gets `spill*scale` [P].
- Average is strong and can turn yellow or skin magenta. `max(R,B)` is gentle. Start at `max` or a mix.
- To hold brightness, add `0.7152*removed` back as neutral light, or as the background colour near edges.
- Despill in linear or display space, but use the same space as the keyer controls. Despill before you premultiply.

**Final composite.** `out = despilled*matte + bg*(1 - matte)`. For edge quality, estimate the foreground: `F = (I - (1 - matte)*K)/matte` where `K` is the screen colour, clamp it, and fall back to despill when `matte` is small.

### 3.7 Tracking and stabilising

**Point track, normalised cross-correlation.** Template `T`, image patch `I`, zero-mean:

```
ncc = sum((I - Im)*(T - Tm)) / sqrt(sum((I - Im)^2) * sum((T - Tm)^2))
```

Search inside the search region. Refine to sub-pixel with a parabola in each axis: `dx = 0.5*(c[-1] - c[+1]) / (c[-1] - 2*c[0] + c[+1])`. Report `ncc` as confidence. Stop, or hold and predict, when it falls below about 0.8 [D]. Guard against a flat patch, where the denominator is 0.

**Lucas-Kanade.** `[sum Ix*Ix, sum Ix*Iy; sum Ix*Iy, sum Iy*Iy] * d = -[sum Ix*It; sum Iy*It]`. Iterate, on an image pyramid of 3 to 4 levels. Reject a point when the smaller eigenvalue is low. Check forward then backward and drop points that do not return.

**From points to motion.** One point gives position. Two give scale and rotation: `s = |b' - a'|/|b - a|`, `r = angle(b' - a') - angle(b - a)`. Four give a homography. Solve `x' = (h1 x + h2 y + h3)/(h7 x + h8 y + 1)` by least squares with RANSAC. A planar track is a homography fit to many points in the plane, chained frame to frame with drift correction to a reference frame.

**Stabiliser.** Estimate per-frame similarity `M_i`. Accumulate `C_i = M_1..M_i` as `(x, y, log s, r)`. Smooth with a Gaussian to `C~_i`. Warp by `C~_i * C_i^-1`. Crop by the largest needed scale. Unwrap `r` first.

**3D camera solve** needs feature tracks, fundamental matrix, triangulation and bundle adjustment. It is large. Put it in a later release [D].

### 3.8 Loudness, ITU-R BS.1770-5 (November 2023)

**K-weighting at 48 kHz.** Two biquads in series. The values below match Table 1 and Table 2 excerpts [S] and a from-scratch derivation [C] to 10 digits.

`y[n] = b0*x[n] + b1*x[n-1] + b2*x[n-2] - a1*y[n-1] - a2*y[n-2]`

| | Stage 1, high shelf | Stage 2, high pass (RLB) |
|---|---|---|
| b0 | 1.53512485958697 | 1.0 |
| b1 | -2.69169618940638 | -2.0 |
| b2 | 1.19839281085285 | 1.0 |
| a1 | -1.69065929318241 | -1.99004745483398 |
| a2 | 0.73248077421585 | 0.99007225036621 |

**Other sample rates.** The table is for 48 kHz only. Derive per rate, as libebur128 does [P, MIT]:

```
stage 1: f0 = 1681.974450955533, G = 3.999843853973347 dB, Q = 0.7071752369554196
  K = tan(pi*f0/fs);  Vh = 10^(G/20);  Vb = Vh^0.4996667741545416
  a0 = 1 + K/Q + K*K
  b0 = (Vh + Vb*K/Q + K*K)/a0;  b1 = 2*(K*K - Vh)/a0;  b2 = (Vh - Vb*K/Q + K*K)/a0
  a1 = 2*(K*K - 1)/a0;          a2 = (1 - K/Q + K*K)/a0
stage 2: f0 = 38.13547087602444, Q = 0.5003270373238773, same K and a0
  b = 1, -2, 1 (not divided by a0);  a1 = 2*(K*K - 1)/a0;  a2 = (1 - K/Q + K*K)/a0
```

At 44.1 kHz [C]: stage 1 `b = 1.53084123, -2.65098000, 1.16907908`, `a = -1.66365511, 0.71259543`; stage 2 `a = -1.98916967, 0.98919904`.

Use f64 state. Stage 2 has poles very close to 1 and f32 state drifts.

**Block energy and loudness.**

```
z_i = mean of squares of K-weighted channel i over the block
E   = sum_i G_i * z_i
L   = -0.691 + 10*log10(E)          LKFS, same as LUFS
G   = 1.0 for L, R, C;  1.41 for Ls, Rs;  LFE is not counted
```

The 1.41 weight is confirmed in libebur128 for channels at 60, 90 and 110 degrees azimuth [P]. LFE exclusion and larger surround weights are in the summary of BS.1770-5 [S].

**Integrated loudness, gated** [S, and P in libebur128].

1. Blocks of 400 ms, overlap 75 percent, so a new block every 100 ms. Drop an unfinished last block.
2. Keep blocks with `L > -70` LKFS.
3. Average the energies `E` of those blocks. Relative gate `= L(mean) - 10` LU.
4. Keep blocks above both gates. Integrated loudness is `L(mean E)` of what is left.
5. Average energies, never dB values. If nothing passes, show "no signal", not minus infinity.

**Momentary** is a 400 ms sliding window. **Short-term** is 3 s. Neither is gated (EBU Tech 3341) [S].

**Loudness range (EBU Tech 3342).** Use short-term values. Absolute gate -70 LUFS. Relative gate -20 LU below the gated mean. `LRA = P95 - P10` [P in libebur128; S for Tech 3342].

**True peak.** Oversample by 4 at 48 kHz and take the largest absolute sample. This is the 48-tap, four-phase filter from BS.1770 Annex 2. The numbers were read from the `cacophony` npm package, which says it quotes the ITU table [T]. Check them against the ITU PDF.

```
phase 0:  0.0017089843750  0.0109863281250 -0.0196533203125  0.0332031250000
         -0.0594482421875  0.1373291015625  0.9721679687500 -0.1022949218750
          0.0476074218750 -0.0266113281250  0.0148925781250 -0.0083007812500
phase 1: -0.0291748046875  0.0292968750000 -0.0517578125000  0.0891113281250
         -0.1665039062500  0.4650878906250  0.7797851562500 -0.2003173828125
          0.1015625000000 -0.0582275390625  0.0330810546875 -0.0189208984375
phase 2: phase 1 reversed
phase 3: phase 0 reversed
```

`TP = 20*log10(max |y|)` dBTP. At 96 kHz use 2 times, at 192 kHz none (libebur128 does this with its own 49-tap windowed sinc) [P]. An integer implementation needs 12.04 dB of headroom before this filter [U]. Float does not.

**Unit tests** [C].

| Signal | Expected |
|---|---|
| 997 Hz sine, 0 dBFS, one front channel | -3.01 LKFS |
| 1 kHz sine, -23 dBFS, both channels in phase | -22.99 LUFS |
| fs/4 sine at 45 degrees, amplitude 0.5 | sample peak -9.03 dBFS, true peak -5.98 dBTP (ideal -6.02) |
| K-weighting gain | -1.13 dB at 100 Hz, +0.69 at 997 Hz, +3.07 at 2 kHz, +4.04 at 10 kHz |

**Normalising.** `gain_dB = target - integrated`. If `true_peak + gain_dB > limit`, either reduce the gain or run a true peak limiter, and tell the user which one happened. Measure again after limiting. FFmpeg `loudnorm` in one pass changes dynamics. Use two passes, or VOUY's own gain and limiter.

### 3.9 Loudness targets

| Target | Integrated | Tolerance | True peak max | Source |
|---|---|---|---|---|
| EBU R 128 v5.0 (Nov 2023) | -23.0 LUFS | +-0.2 LU for measurement error, +-1.0 LU live | -1 dBTP | [S] |
| ATSC A/85:2026-07 (8 July 2026) | -24 LKFS | +-2 dB | -2 dBTP | Values [T], from the 2013 edition and secondary tables. Edition and date [S] |
| Netflix | -27 LKFS, dialogue gated | +-2 LU | -2 dBTP | [S], spec v1.5, may not be the newest |
| Amazon Prime Video | -24 LKFS | +-2 LU | -2 dBTP | [T] |
| Apple Podcasts | -16 LKFS | +-1 dB | -1 dBFS true peak | [S] |
| Spotify | -14 LUFS | | below -1 dBTP | [S] |
| YouTube | -14 LUFS is widely quoted | | | [U]. No official figure was found |
| TikTok, Instagram | none published was found | | | [U] |

Notes.
- Older guides give R 128 a general tolerance of +-0.5 LU. That was the 2014 edition. The EBU page now says +-0.2 LU, or +-1 LU for live [S].
- A/85 was revised in July 2026, the first major revision since 2013. It adds a streaming annex (L) and a one-page summary table (M) [S]. Read the PDF before shipping an A/85 preset.
- Netflix loudness is measured on dialogue only. A programme-gated meter will not give the same number. VOUY needs a dialogue mode (speech detection), or must say that it cannot verify Netflix delivery.
- Label presets for YouTube, TikTok and Instagram as common practice, not platform requirements.

### 3.10 Selectors, text animation, wiggle and particles [D]

**One weight system.** For unit `i` of `N`, position `u = (i + 0.5)/N`. For a falloff, `u` comes from distance to a shape. Range `s` to `e` with offset `o`:

```
x = (u - (s + o)) / (e - s)                guard e == s
square     x in 0..1 ? 1 : 0
ramp up    clamp01(x)
ramp down  1 - clamp01(x)
triangle   clamp01(1 - abs(2*x - 1))
round      sqrt(max(0, 1 - (2*x - 1)^2))
smooth     t = triangle; t*t*(3 - 2*t)
```

Several selectors combine by add, subtract, intersect (multiply), min, max or difference. Each unit gets `property = base + w*delta` for position, rotation and tracking, and `mix(base, target, w)` for scale, opacity and colour. The After Effects shapes may differ in detail [U].

Shape the text first, then split. Units must be grapheme clusters or shaped clusters, not chars. Otherwise emoji, Arabic and Indic text break. A unit's transform is about its own anchor on the baseline.

**Stagger.** `t_i = time - i*delay`. Order can be forward, reverse, from centre or shuffled by a seed.

**Wiggle.** Sum of value noise, smooth and repeatable:

```
w(t) = sum_{o=0}^{oct-1}  amp * mult^o * noise(seed + o, t*freq*2^o)
noise(seed, x): i = floor(x), f = x - i, k = f*f*(3 - 2*f)
                mix(h(seed, i), h(seed, i + 1), k),   h in -1..1 from an integer hash
```

Use one seed per dimension. Adobe's exact noise is not published, so results will not match it.

**Particles.** They must scrub, so prefer closed forms.
- Particle `k` is born at `tb = k/rate`. All its random values come from `hash(seed, k, slot)`. No global random state.
- Age `a = t - tb`. Alive when `0 <= a < life`.
- No drag: `p = p0 + v0*a + 0.5*g*a^2`.
- Linear drag `c`: `p = p0 + (v0 - g/c)*(1 - exp(-c*a))/c + g*a/c`. Use the no-drag form when `c` is near 0.
- Turbulence, collision and attraction need steps. Use a fixed step (1/120 s or finer), start at the clip start, and store a state snapshot every second for seeking.
- Render as instanced quads, premultiplied. Sort back to front only for non-additive blending.

### 3.11 2.5D camera [D, with S for the After Effects model]

```
zoom_px  = comp_width * focal_mm / film_width_mm
hfov     = 2*atan(film_width_mm / (2*focal_mm))
view     = inverse(camera_world)
screen_x = comp_width/2  + zoom_px * xv / zv
screen_y = comp_height/2 + zoom_px * yv / zv
```

After Effects uses Y down and Z into the screen, and measures zoom in pixels [U]. A layer at distance `zoom` shows at 100 percent. Default camera distance equals zoom, so adding a camera does not change the frame.

For film width 36 mm and a 1920 px comp [C]:

| mm | hfov | zoom px |
|---|---|---|
| 15 | 100.39 | 800 |
| 24 | 73.74 | 1280 |
| 35 | 54.43 | 1866.67 |
| 50 | 39.60 | 2666.67 |
| 80 | 25.36 | 4266.67 |
| 135 | 15.19 | 7200 |

**Depth of field, thin lens.** Aperture diameter `A = f/N`, focus distance `s`, object distance `d`, all in one unit:

```
coc = A * f/(s - f) * abs(d - s)/d
blur_diameter_px = coc / film_width * comp_width * blur_level
```

**Rules.** Sort flat layers back to front by camera-space depth of the anchor. Intersecting layers need a depth test or per-layer splits. Clip at a near plane before the divide. Motion blur: average `n` sub-frames over the shutter, `shutter_seconds = (angle/360)/fps`. For transforms alone, sample the matrices rather than the whole frame.

---

## 4. Suggested order of work [D]

1. Keyframe segment model, bezier solve, auto-clamped handles, value and speed graph. (3.2, 3.3)
2. Premultiplied linear compositor, W3C blend modes, mattes. (3.1)
3. LGGO form B, curves, saturation, scopes, Rec.709 output. (3.4)
4. YCbCr key with despill, then the colour difference key. (3.6)
5. BS.1770 meter, true peak, normalise on export. (3.8, 3.9)
6. Weight system for text and duplicates, wiggle, transitions as nodes. (3.10, 2.4)
7. Point tracker, stabiliser, then planar. (3.7)
8. Camera, depth of field, particles. (3.10, 3.11)
9. PQ and HLG, camera logs, ACES 2 as a baked LUT. (3.5)

Each step has test values in this file. Turn them into unit tests first.

---

## 5. Open checks

- BS.1770-5 PDF: confirm the true peak table, the 12.04 dB note and the azimuth rule for surround weights.
- A/85:2026-07 PDF: confirm target, tolerance and true peak limit. Read annex L for streaming.
- After Effects: compare the speed and influence mapping in 3.3 with real exported curves.
- Rive: confirm whether free `.riv` export exists today.
- Measure `rquickjs` and `boa_engine` size in a release build.
- Licence review before copying any GPL or LGPL code. The formulas here are written from the maths, not pasted from source.

---

## 6. Sources

**Read directly [P]**
- W3C Compositing and Blending Level 1: https://github.com/w3c/csswg-drafts/blob/main/compositing-1/Overview.bs
- OpenColorIO grading ops: https://github.com/AcademySoftwareFoundation/OpenColorIO/tree/main/src/OpenColorIO/ops/gradingprimary
- ACES tone scale: https://github.com/aces-aswf/aces-core/blob/main/lib/Lib.Academy.Tonescale.ctl
- Colour (PQ, HLG, logs): https://github.com/colour-science/colour/tree/develop/colour/models/rgb/transfer_functions
- Blender F-curves: https://github.com/blender/blender/blob/main/source/blender/blenkernel/intern/fcurve.cc
- Blender easing: https://github.com/blender/blender/blob/main/source/blender/blenlib/intern/easing.cc
- Blender compositor shaders (colour balance, keying, chroma matte, colour spill): https://github.com/blender/blender/tree/main/source/blender/compositor/shaders
- FFmpeg `vf_chromakey.c`, `vf_despill.c`, `blend_modes.c`: https://github.com/FFmpeg/FFmpeg/tree/master/libavfilter
- OBS chroma key: https://github.com/obsproject/obs-studio/blob/master/plugins/obs-filters/data/chroma_key_filter.effect
- libebur128: https://github.com/jiixyj/libebur128/blob/master/ebur128/ebur128.c
- After Effects expression and scripting references (community maintained): https://github.com/docsforadobe/after-effects-expression-reference and https://github.com/docsforadobe/after-effects-scripting-guide
- cacophony 0.45.1 (true peak table): https://www.npmjs.com/package/cacophony

**Search excerpts of official pages [S]**
- BS.1770-5: https://www.itu.int/dms_pubrec/itu-r/rec/bs/R-REC-BS.1770-5-202311-I!!PDF-E.pdf
- BT.2408-9: https://www.itu.int/dms_pub/itu-r/opb/rep/R-REP-BT.2408-9-2026-PDF-E.pdf
- EBU loudness: https://tech.ebu.ch/loudness , https://tech.ebu.ch/docs/tech/tech3341.pdf , https://tech.ebu.ch/docs/tech/tech3342.pdf
- ATSC A/85:2026-07: https://www.atsc.org/wp-content/uploads/2026/07/A85-2026-07.pdf
- Netflix sound mix: https://backlothelp.netflix.com/hc/en-us/articles/360001794307-Netflix-Sound-Mix-Specifications-Best-Practices-v1-5
- Apple Podcasts audio: https://podcasters.apple.com/support/audio-requirements
- Spotify loudness: https://support.spotify.com/bt/artists/article/loudness-normalization/
- After Effects: https://helpx.adobe.com/au/after-effects/desktop/what-s-new/whats-new.html , https://helpx.adobe.com/after-effects/using/speed.html , https://helpx.adobe.com/after-effects/using/cameras-lights-points-interest.html , https://helpx.adobe.com/after-effects/desktop/animate-in-after-effects/track-motion/tracking-stabilizing-motion-cs5.html
- Blender 5.2 sequencer: https://developer.blender.org/docs/release_notes/5.2/sequencer/
- Nuke: https://learn.foundry.com/nuke/content/release_notes/nuke_17.1.html , https://learn.foundry.com/nuke/content/comp_environment/merging/merge_operations.html
- Cavalry: https://cavalry.studio/docs/nodes/utilities/falloff/ , https://www.canva.com/newsroom/news/cavalry/
- Rive: https://rive.app/docs/editor/data-binding , https://rive.app/docs/account-admin/pricing
- ACES: https://docs.acescentral.com/system-components/output-transforms/
- Fairlight: https://www.blackmagicdesign.com/products/davinciresolve/fairlight

**Press and community [T]**
- https://www.cgchannel.com/2026/11/adobe-releases-after-effects-27-0/
- https://www.cgchannel.com/2026/04/canva-makes-motion-graphics-and-animation-app-cavalry-free/
- https://petapixel.com/2026/06/03/davinci-resolve-21-officially-released-with-new-photo-editing-ai-tools/
- https://www.production-expert.com/loudness-delivery-specs
- https://davinciresolveclub.com/davinci-resolve-fusion-particles/
