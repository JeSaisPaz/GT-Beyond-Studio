import * as THREE from "three";

/** What a car reflects: the surroundings `carrender` has (`environment` in rust/carrender/src/render.rs), so that its paint looks in the view as in the pictures of it. */
export function surroundings(renderer: THREE.WebGLRenderer): THREE.Texture {
  const all = new THREE.Scene();
  const shell = new THREE.Mesh(new THREE.SphereGeometry(10, 48, 32), new THREE.ShaderMaterial({
    side: THREE.BackSide, depthWrite: false,
    vertexShader: "varying vec3 at; void main() { at = position; gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0); }",
    fragmentShader: `varying vec3 at;
      void main() {
        vec3 to = normalize(at);
        vec3 colour = mix(vec3(0.72, 0.76, 0.80), to.y >= 0.0 ? vec3(0.24, 0.38, 0.58) : vec3(0.075, 0.08, 0.09), sqrt(abs(to.y)));
        colour += vec3(1.0, 0.98, 0.92) * (1.4 * pow(max(dot(to, normalize(vec3(0.55, 0.45, -0.70))), 0.0), 18.0)
          + 0.8 * pow(max(dot(to, normalize(vec3(-0.75, 0.25, 0.35))), 0.0), 36.0));
        gl_FragColor = vec4(colour, 1.0);
      }`,
  }));
  all.add(shell);
  const maker = new THREE.PMREMGenerator(renderer);
  const { texture } = maker.fromScene(all);
  maker.dispose();
  shell.geometry.dispose();
  shell.material.dispose();
  return texture;
}
