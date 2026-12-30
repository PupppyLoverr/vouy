---
name: vouy-3d-stage
description: Real 3D for websites with three.js, from light and materials to phones and loading. Use when a page needs a 3D object, character, scene or shader.
version: 1.4.0
---

# 3D that looks real and stays smooth

Use 3D when the thing has a body: a product, a character, a place. Never as a floating blob in the background. If the user asks for 3D, build real 3D, not a flat picture of it.

## Set up once
```js
import * as THREE from "three";
import { RoomEnvironment } from "three/examples/jsm/environments/RoomEnvironment.js";

const renderer = new THREE.WebGLRenderer({ canvas, antialias: true, alpha: true, powerPreference: "high-performance" });
renderer.outputColorSpace = THREE.SRGBColorSpace;
renderer.toneMapping = THREE.ACESFilmicToneMapping;
const scene = new THREE.Scene();
const pmrem = new THREE.PMREMGenerator(renderer);
scene.environment = pmrem.fromScene(new RoomEnvironment(), .04).texture;
const camera = new THREE.PerspectiveCamera(30, 1, .1, 100);
```
- Most of the look comes from the environment light. Metal and lacquer without one look dead.
- Add one soft key light: a `SpotLight` far away with `penumbra` .6. Never a point light close to a glossy surface.
- A long lens (25 to 35 degrees) makes objects look like product photos. A wide one makes them look like toys.
- Color pictures use `SRGBColorSpace`. Normal, roughness and bump maps use none.

## Fit the object at any size
```js
function fit(radius, margin = 1.15) {
  const v = THREE.MathUtils.degToRad(camera.fov) / 2, h = Math.atan(Math.tan(v) * camera.aspect);
  camera.position.setLength(radius * margin / Math.sin(Math.min(v, h)));
}
new ResizeObserver(() => {
  const w = canvas.clientWidth, h = canvas.clientHeight;
  if (!w || !h) return;
  renderer.setPixelRatio(Math.min(devicePixelRatio, 2));
  renderer.setSize(w, h, false);
  camera.aspect = w / h; camera.updateProjectionMatrix();
  fit(1);
}).observe(canvas);
```
Set the camera's direction before the first `fit`. Leave room for shadows and for whatever moves.

## Materials that read
| Want | Start with |
| --- | --- |
| Balloon, candy | `MeshPhysicalMaterial` roughness .15, clearcoat 1, saturated color |
| Clay | roughness .85, a light bump map, warm light |
| Glass | transmission 1, thickness .5, roughness .05, ior 1.45 |
| Brushed metal | metalness 1, roughness .3, anisotropy .8 |
| Knit, fabric | a normal map, sheen 1, roughness 1 |
| Fur | 20 to 40 shells drawn as one instanced mesh, each pushed out along the normal and cut by noise, darker at the root, bent by wind |
| Grass, flowers | instanced blades, wind in the vertex shader, two or three greens, darker at the bottom |

Round every edge a little. Nothing real has a perfect corner, and the edge is where light shows.

## Make it feel alive
- Idle: a slow breath of 1 to 2 percent, a blink every few seconds, eyes that follow the pointer softly.
- Follow the pointer with `x += (target - x) * (1 - Math.exp(-dt / 120))`, so it feels the same at any frame rate.
- Scroll sets a target, and the object eases smoothly toward it using requestAnimationFrame.
- Things that land squash a little, once. No endless bouncing.

## Keep it smooth
- One renderer for the page when you can. Browsers drop old ones after about eight to sixteen.
- Draw only while the canvas is on screen and the tab is open: `IntersectionObserver` and `visibilitychange`.
- Instancing for anything repeated. Under about 100 draw calls on a phone.
- If frames take over 22 ms for a second, lower the pixel ratio in steps, down to 1. Then drop counts: fewer blades, fewer shells.
- Models: meshopt or Draco, textures as KTX2 or WebP at 1024 to 2048.
- `dispose()` geometry, materials and textures when a scene goes away.
- On `webglcontextlost`, prevent the default and show a still picture.

## Load without stutter
The first draw compiles shaders and freezes the page. Do it behind a loader, for every scene, before anyone scrolls.
```js
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
async function prepare(parts, onProgress) {
  let done = 0;
  await Promise.race([wait(12000), (async () => {
    for (const part of parts) {
      try { await part.load(); await renderer.compileAsync(part.scene, part.camera); renderer.render(part.scene, part.camera); } catch {}
      onProgress(++done / parts.length);
    }
  })()]);
}
```
The loader shows real progress in the brand's own shape, never waits over 12 seconds, and still opens the page when 3D fails. Text and links are in the page the whole time.

## Reduced motion and no WebGL
Draw one good frame and stop. Without WebGL, show a still picture of the same scene.

## Check
Look at the edges of the canvas for cut feet, hair or shadows. Look at full size for jagged edges and soft textures. Test at 390 x 844 and 1440 x 900, scroll fast, leave the tab and come back.
