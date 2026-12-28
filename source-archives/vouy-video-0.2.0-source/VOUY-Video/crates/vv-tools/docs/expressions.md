# Expressions

A formula can drive any number, point or colour. It runs for every frame.

Variables: `value` (the setting without the formula), `x`, `y`, `time` (seconds in the clip), `frame`, `fps`, `index`, `pi`.

Functions: `sin cos tan abs floor ceil round sqrt exp min max clamp lerp smooth step mod pow noise random wiggle(freq, amount) pulse(freq) beat(bpm) loop(seconds)`.

`wiggle` already holds the value of the setting, so it stands alone.

For points and colours the formula runs once per component. `index` is 0 for the first one.

| Effect | Setting | Formula |
| --- | --- | --- |
| Handheld shake | `transform.position` | `wiggle(2, 12)` |
| Pulse with music | `transform.scale` | `value + beat(120) * 6` |
| Float | `transform.position` | `value + sin(time * 1.5 + index) * 8` |
| Blink | `transform.opacity` | `step(0.5, mod(time * 2, 1)) * 100` |
