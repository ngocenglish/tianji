import * as THREE from "three";
import type { AssistantState } from "../shared/types";
import { AstrolabeCanvas } from "./astrolabeCanvas";

const TRIGRAMS = ["☰", "☱", "☲", "☳", "☴", "☵", "☶", "☷"];

interface Palette3D {
  outerColor: number;
  gimbalColor: number;
  ensoColor: number;
  beadColor: number;
  sealHex: string;
  keyColor: number;
  rimColor: number;
  speedMult: number;
  particleLift: number;
}

const PALETTES: Record<AssistantState, Palette3D> = {
  dormant: {
    outerColor: 0x3b352e,
    gimbalColor: 0x8e6f3a,
    ensoColor: 0x2e595b,
    beadColor: 0x3d7073,
    sealHex: "#b83227",
    keyColor: 0xf7efe0,
    rimColor: 0x5c9093,
    speedMult: 0.65,
    particleLift: 0.08
  },
  connecting: {
    outerColor: 0x2a2621,
    gimbalColor: 0xb28943,
    ensoColor: 0x2e595b,
    beadColor: 0x4ca19c,
    sealHex: "#c2362a",
    keyColor: 0xfff5e0,
    rimColor: 0x6cb8b4,
    speedMult: 2.1,
    particleLift: 0.35
  },
  listening: {
    outerColor: 0x213f40,
    gimbalColor: 0xa48041,
    ensoColor: 0x3f8f8c,
    beadColor: 0x59bdb5,
    sealHex: "#b83227",
    keyColor: 0xf4f0e6,
    rimColor: 0x6fd0c8,
    speedMult: 1.45,
    particleLift: 0.28
  },
  speaking: {
    outerColor: 0x234446,
    gimbalColor: 0xc29648,
    ensoColor: 0x4ea8a1,
    beadColor: 0xe6b868,
    sealHex: "#cc3528",
    keyColor: 0xfff4d9,
    rimColor: 0x77d8cf,
    speedMult: 2.25,
    particleLift: 0.42
  },
  acting: {
    outerColor: 0x1a1816,
    gimbalColor: 0xd9ab52,
    ensoColor: 0x448d8a,
    beadColor: 0xf0c96f,
    sealHex: "#d13728",
    keyColor: 0xfff6dc,
    rimColor: 0xd9ab52,
    speedMult: 3.1,
    particleLift: 0.58
  },
  killed: {
    outerColor: 0x6a1c15,
    gimbalColor: 0x8a2820,
    ensoColor: 0x9c2820,
    beadColor: 0xd94436,
    sealHex: "#8d1d15",
    keyColor: 0xffd5cf,
    rimColor: 0xd94436,
    speedMult: 0.28,
    particleLift: 0.04
  },
  error: {
    outerColor: 0x6a1c15,
    gimbalColor: 0x8a2820,
    ensoColor: 0xa63128,
    beadColor: 0xd94436,
    sealHex: "#961f16",
    keyColor: 0xffdad4,
    rimColor: 0xd94436,
    speedMult: 0.35,
    particleLift: 0.05
  }
};

function createBaguaRingTexture(): THREE.CanvasTexture {
  const w = 1024;
  const h = 128;
  const c = document.createElement("canvas");
  c.width = w;
  c.height = h;
  const ctx = c.getContext("2d")!;

  // Antique dark pine-soot bronze base
  ctx.fillStyle = "#2b2723";
  ctx.fillRect(0, 0, w, h);

  // Subtle brushed bronze bands
  ctx.fillStyle = "#8c6d38";
  ctx.fillRect(0, 8, w, 6);
  ctx.fillRect(0, h - 14, w, 6);

  // Fine Hồi Văn-inspired repeating ticks
  ctx.strokeStyle = "rgba(218, 186, 122, 0.45)";
  ctx.lineWidth = 2;
  for (let i = 0; i < 64; i++) {
    const x = (i / 64) * w;
    ctx.beginPath();
    ctx.moveTo(x, 18);
    ctx.lineTo(x, i % 4 === 0 ? 36 : 28);
    ctx.moveTo(x, h - 18);
    ctx.lineTo(x, i % 4 === 0 ? h - 36 : h - 28);
    ctx.stroke();
  }

  // Eight Trigrams carved cleanly along the band
  ctx.fillStyle = "#f2e5c6";
  ctx.font = "bold 46px 'Segoe UI Symbol', 'Palatino Linotype', serif";
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  for (let i = 0; i < TRIGRAMS.length; i++) {
    const x = ((i + 0.5) / TRIGRAMS.length) * w;
    ctx.fillText(TRIGRAMS[i], x, h / 2 + 2);
  }

  const tex = new THREE.CanvasTexture(c);
  tex.wrapS = THREE.RepeatWrapping;
  tex.wrapT = THREE.ClampToEdgeWrapping;
  tex.colorSpace = THREE.SRGBColorSpace;
  return tex;
}

function createSealSpriteTexture(sealHex: string): THREE.CanvasTexture {
  const s = 256;
  const c = document.createElement("canvas");
  c.width = s;
  c.height = s;
  const ctx = c.getContext("2d")!;

  ctx.clearRect(0, 0, s, s);

  // Soft outer vermilion aura
  const aura = ctx.createRadialGradient(s / 2, s / 2, 48, s / 2, s / 2, 126);
  aura.addColorStop(0, "rgba(184, 50, 39, 0.42)");
  aura.addColorStop(1, "rgba(184, 50, 39, 0)");
  ctx.fillStyle = aura;
  ctx.beginPath();
  ctx.arc(s / 2, s / 2, 126, 0, Math.PI * 2);
  ctx.fill();

  // Traditional square Cinnabar chop seal
  const pad = 42;
  const size = s - pad * 2;
  ctx.fillStyle = sealHex;
  ctx.beginPath();
  ctx.roundRect(pad, pad, size, size, 18);
  ctx.fill();

  // Carved inner Xuan-ivory border
  ctx.strokeStyle = "rgba(247, 242, 232, 0.88)";
  ctx.lineWidth = 6;
  ctx.beginPath();
  ctx.roundRect(pad + 14, pad + 14, size - 28, size - 28, 10);
  ctx.stroke();

  // Crisp 天机 glyphs
  ctx.fillStyle = "#f7f2e8";
  ctx.font = "bold 62px 'Palatino Linotype', 'Microsoft YaHei', Georgia, serif";
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.fillText("天机", s / 2, s / 2 + 4);

  const tex = new THREE.CanvasTexture(c);
  tex.colorSpace = THREE.SRGBColorSpace;
  return tex;
}

function createSoftDotTexture(): THREE.CanvasTexture {
  const s = 64;
  const c = document.createElement("canvas");
  c.width = s;
  c.height = s;
  const ctx = c.getContext("2d")!;
  const grad = ctx.createRadialGradient(s / 2, s / 2, 2, s / 2, s / 2, s / 2);
  grad.addColorStop(0, "rgba(255,255,255,1)");
  grad.addColorStop(0.45, "rgba(255,255,255,0.65)");
  grad.addColorStop(1, "rgba(255,255,255,0)");
  ctx.fillStyle = grad;
  ctx.fillRect(0, 0, s, s);
  return new THREE.CanvasTexture(c);
}

/**
 * Real-time Three.js WebGL 3D Thủy Mặc Armillary Sphere (Hồn Thiên Nghi).
 * Gracefully falls back to 2D Enso canvas if WebGL context cannot be created.
 */
export class Armillary3DOrb {
  private canvas: HTMLCanvasElement;
  private fallback2d: AstrolabeCanvas | null = null;
  private renderer: THREE.WebGLRenderer | null = null;
  private scene: THREE.Scene | null = null;
  private camera: THREE.PerspectiveCamera | null = null;
  private rig: THREE.Group | null = null;
  private outerRing: THREE.Mesh | null = null;
  private gimbalRing: THREE.Group | null = null;
  private ensoRing: THREE.Mesh | null = null;
  private crystalCore: THREE.Mesh | null = null;
  private wireCage: THREE.LineSegments | null = null;
  private sealSprite: THREE.Sprite | null = null;
  private particles: THREE.Points | null = null;
  private particleAngles: Float32Array = new Float32Array(0);
  private particleRadii: Float32Array = new Float32Array(0);
  private particleSpeeds: Float32Array = new Float32Array(0);
  private particleY: Float32Array = new Float32Array(0);
  private keyLight: THREE.DirectionalLight | null = null;
  private rimLight: THREE.PointLight | null = null;
  private backdropDisc: THREE.Mesh | null = null;

  private outerMat: THREE.MeshStandardMaterial | null = null;
  private gimbalMat: THREE.MeshStandardMaterial | null = null;
  private ensoMat: THREE.MeshStandardMaterial | null = null;
  private beadMat: THREE.MeshStandardMaterial | null = null;
  private sealHexCurrent = "";

  private state: AssistantState = "dormant";
  private amplitude = 0;
  private targetTiltX = 0;
  private targetTiltY = 0;
  private currentTiltX = 0;
  private currentTiltY = 0;
  private phase = 0;
  private lastTs = 0;
  private rafId = 0;
  private destroyed = false;
  private disposedTextures: THREE.Texture[] = [];

  constructor(canvas: HTMLCanvasElement) {
    this.canvas = canvas;
    try {
      this.initWebGL();
      document.addEventListener("visibilitychange", this.handleVisibility);
      this.lastTs = performance.now();
      this.loop(this.lastTs);
    } catch {
      this.cleanupWebGL();
      this.fallback2d = new AstrolabeCanvas(canvas);
    }
  }

  private initWebGL(): void {
    const renderer = new THREE.WebGLRenderer({
      canvas: this.canvas,
      alpha: true,
      antialias: true,
      powerPreference: "default"
    });
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    renderer.setPixelRatio(dpr);
    renderer.setSize(146, 146, false);
    renderer.setClearColor(0x000000, 0);
    this.renderer = renderer;

    const scene = new THREE.Scene();
    this.scene = scene;

    const camera = new THREE.PerspectiveCamera(38, 1, 0.1, 30);
    camera.position.set(0, 0, 5.2);
    this.camera = camera;

    // Warm Xuan-paper ambient + directional key + celadon rim light
    scene.add(new THREE.AmbientLight(0xf6efe0, 1.05));
    const keyLight = new THREE.DirectionalLight(0xfff4dc, 1.9);
    keyLight.position.set(3.5, 4.0, 5.0);
    scene.add(keyLight);
    this.keyLight = keyLight;

    const rimLight = new THREE.PointLight(0x5c9093, 2.2, 12);
    rimLight.position.set(-2.6, -2.0, 2.6);
    scene.add(rimLight);
    this.rimLight = rimLight;

    const rig = new THREE.Group();
    scene.add(rig);
    this.rig = rig;

    // Subtle translucent Xuan rice-paper backing medallion
    const discGeo = new THREE.CircleGeometry(1.56, 48);
    const discMat = new THREE.MeshBasicMaterial({
      color: 0xf4eee1,
      transparent: true,
      opacity: 0.72,
      depthWrite: false
    });
    const disc = new THREE.Mesh(discGeo, discMat);
    disc.position.z = -1.15;
    rig.add(disc);
    this.backdropDisc = disc;

    // 1. Outer 3D Engraved Bagua Ring
    const baguaTex = createBaguaRingTexture();
    this.disposedTextures.push(baguaTex);
    const outerGeo = new THREE.TorusGeometry(1.26, 0.11, 20, 72);
    const outerMat = new THREE.MeshStandardMaterial({
      map: baguaTex,
      roughness: 0.42,
      metalness: 0.48
    });
    const outerRing = new THREE.Mesh(outerGeo, outerMat);
    outerRing.rotation.x = 0.42;
    rig.add(outerRing);
    this.outerRing = outerRing;
    this.outerMat = outerMat;

    // 2. Middle 3D Celestial Armillary Gimbal Ring with 4 Jade-Celadon beads
    const gimbalGroup = new THREE.Group();
    const gimbalGeo = new THREE.TorusGeometry(0.98, 0.048, 14, 64);
    const gimbalMat = new THREE.MeshStandardMaterial({
      color: 0x8e6f3a,
      roughness: 0.3,
      metalness: 0.76
    });
    const gimbalMesh = new THREE.Mesh(gimbalGeo, gimbalMat);
    gimbalGroup.add(gimbalMesh);

    const beadGeo = new THREE.SphereGeometry(0.085, 16, 16);
    const beadMat = new THREE.MeshStandardMaterial({
      color: 0x3d7073,
      roughness: 0.2,
      metalness: 0.35,
      emissive: 0x163133,
      emissiveIntensity: 0.6
    });
    for (let i = 0; i < 4; i++) {
      const a = (Math.PI / 2) * i;
      const bead = new THREE.Mesh(beadGeo, beadMat);
      bead.position.set(Math.cos(a) * 0.98, Math.sin(a) * 0.98, 0);
      gimbalGroup.add(bead);
    }
    gimbalGroup.rotation.y = 0.65;
    gimbalGroup.rotation.x = -0.58;
    rig.add(gimbalGroup);
    this.gimbalRing = gimbalGroup;
    this.gimbalMat = gimbalMat;
    this.beadMat = beadMat;

    // 3. Inner 3D Enso Celadon-Ink Aura Ring
    const ensoGeo = new THREE.TorusGeometry(0.76, 0.028, 12, 56, Math.PI * 1.72);
    const ensoMat = new THREE.MeshStandardMaterial({
      color: 0x2e595b,
      roughness: 0.35,
      metalness: 0.2,
      transparent: true,
      opacity: 0.85
    });
    const ensoRing = new THREE.Mesh(ensoGeo, ensoMat);
    ensoRing.rotation.x = 0.92;
    rig.add(ensoRing);
    this.ensoRing = ensoRing;
    this.ensoMat = ensoMat;

    // 4. Central 3D Faceted Spirit Core + Wireframe Cage + Cinnabar 天机 Seal Sprite
    const coreGeo = new THREE.OctahedronGeometry(0.56, 0);
    const coreMat = new THREE.MeshStandardMaterial({
      color: 0xf4eee0,
      roughness: 0.16,
      metalness: 0.15,
      transparent: true,
      opacity: 0.26,
      emissive: 0x2f5a5c,
      emissiveIntensity: 0.35
    });
    const core = new THREE.Mesh(coreGeo, coreMat);
    rig.add(core);
    this.crystalCore = core;

    const edges = new THREE.EdgesGeometry(coreGeo);
    const cageMat = new THREE.LineBasicMaterial({
      color: 0xb68d46,
      transparent: true,
      opacity: 0.72
    });
    const wireCage = new THREE.LineSegments(edges, cageMat);
    rig.add(wireCage);
    this.wireCage = wireCage;

    const sealTex = createSealSpriteTexture(PALETTES.dormant.sealHex);
    this.disposedTextures.push(sealTex);
    this.sealHexCurrent = PALETTES.dormant.sealHex;
    const sealMat = new THREE.SpriteMaterial({
      map: sealTex,
      transparent: true,
      depthTest: false
    });
    const sealSprite = new THREE.Sprite(sealMat);
    sealSprite.scale.set(0.86, 0.86, 1);
    rig.add(sealSprite);
    this.sealSprite = sealSprite;

    // 5. 3D Incense / Ink-Mist / Gold-Dust Vortex Particles
    const count = 84;
    const positions = new Float32Array(count * 3);
    const colors = new Float32Array(count * 3);
    this.particleAngles = new Float32Array(count);
    this.particleRadii = new Float32Array(count);
    this.particleSpeeds = new Float32Array(count);
    this.particleY = new Float32Array(count);

    const paletteColors = [
      new THREE.Color(0x23201c), // pine-soot ink
      new THREE.Color(0x3a6f72), // celadon mist
      new THREE.Color(0xc59a4a), // antique gold dust
      new THREE.Color(0xb83227)  // cinnabar spark
    ];

    for (let i = 0; i < count; i++) {
      const a = Math.random() * Math.PI * 2;
      const r = 0.85 + Math.random() * 0.92;
      const y = (Math.random() - 0.5) * 1.9;
      this.particleAngles[i] = a;
      this.particleRadii[i] = r;
      this.particleSpeeds[i] = 0.25 + Math.random() * 0.65;
      this.particleY[i] = y;

      positions[i * 3] = Math.cos(a) * r;
      positions[i * 3 + 1] = y;
      positions[i * 3 + 2] = Math.sin(a) * r;

      const pick = paletteColors[i % 10 === 0 ? 3 : i % 3];
      colors[i * 3] = pick.r;
      colors[i * 3 + 1] = pick.g;
      colors[i * 3 + 2] = pick.b;
    }

    const ptGeo = new THREE.BufferGeometry();
    ptGeo.setAttribute("position", new THREE.BufferAttribute(positions, 3));
    ptGeo.setAttribute("color", new THREE.BufferAttribute(colors, 3));

    const dotTex = createSoftDotTexture();
    this.disposedTextures.push(dotTex);

    const ptMat = new THREE.PointsMaterial({
      size: 0.12,
      map: dotTex,
      vertexColors: true,
      transparent: true,
      opacity: 0.82,
      depthWrite: false
    });

    const points = new THREE.Points(ptGeo, ptMat);
    rig.add(points);
    this.particles = points;
  }

  private handleVisibility = (): void => {
    if (this.destroyed || this.fallback2d) return;
    if (document.hidden) {
      if (this.rafId) {
        cancelAnimationFrame(this.rafId);
        this.rafId = 0;
      }
    } else if (!this.rafId) {
      this.lastTs = performance.now();
      this.loop(this.lastTs);
    }
  };

  setState(next: AssistantState): void {
    this.state = next;
    if (this.fallback2d) {
      this.fallback2d.setState(next);
      return;
    }
    const pal = PALETTES[next];
    if (this.sealSprite && pal.sealHex !== this.sealHexCurrent) {
      const nextTex = createSealSpriteTexture(pal.sealHex);
      const oldMat = this.sealSprite.material as THREE.SpriteMaterial;
      oldMat.map?.dispose();
      oldMat.map = nextTex;
      oldMat.needsUpdate = true;
      this.sealHexCurrent = pal.sealHex;
    }
  }

  setAmplitude(value: number): void {
    const clamped = Math.max(0, Math.min(1, Number.isFinite(value) ? value : 0));
    this.amplitude = this.amplitude * 0.7 + clamped * 0.3;
    if (this.fallback2d) this.fallback2d.setAmplitude(value);
  }

  setPointerTilt(nx: number, ny: number): void {
    // Clamp gently to [-1, 1] -> ±0.32 rad 3D parallax
    const cx = Math.max(-1, Math.min(1, nx));
    const cy = Math.max(-1, Math.min(1, ny));
    this.targetTiltY = cx * 0.32;
    this.targetTiltX = cy * 0.28;
  }

  private loop = (ts: number): void => {
    if (this.destroyed || document.hidden) return;
    const dt = Math.min(0.05, Math.max(0.001, (ts - this.lastTs) / 1000));
    this.lastTs = ts;

    const pal = PALETTES[this.state];
    this.phase += dt * pal.speedMult;
    this.amplitude *= Math.pow(0.24, dt);

    // Smooth damped pointer tilt
    const damp = 1 - Math.exp(-dt * 8);
    this.currentTiltX += (this.targetTiltX - this.currentTiltX) * damp;
    this.currentTiltY += (this.targetTiltY - this.currentTiltY) * damp;

    // Lerp light & material hues subtly toward state palette
    if (this.keyLight) this.keyLight.color.lerp(new THREE.Color(pal.keyColor), damp);
    if (this.rimLight) this.rimLight.color.lerp(new THREE.Color(pal.rimColor), damp);
    if (this.gimbalMat) this.gimbalMat.color.lerp(new THREE.Color(pal.gimbalColor), damp);
    if (this.ensoMat) this.ensoMat.color.lerp(new THREE.Color(pal.ensoColor), damp);
    if (this.beadMat) this.beadMat.color.lerp(new THREE.Color(pal.beadColor), damp);
    if (this.outerMat) this.outerMat.color.lerp(new THREE.Color(0xffffff), damp * 0.5);

    if (this.rig) {
      this.rig.rotation.x = this.currentTiltX + Math.sin(this.phase * 0.7) * 0.06;
      this.rig.rotation.y = this.currentTiltY + Math.cos(this.phase * 0.5) * 0.08;
      this.rig.position.y = Math.sin(this.phase * 1.15) * 0.06;
    }

    if (this.outerRing) {
      this.outerRing.rotation.z = this.phase * 0.42;
      this.outerRing.rotation.x = 0.46 + Math.sin(this.phase * 0.6) * 0.14 + this.amplitude * 0.18;
      const os = 1 + this.amplitude * 0.04;
      this.outerRing.scale.set(os, os, os);
    }

    if (this.gimbalRing) {
      this.gimbalRing.rotation.y = -this.phase * 0.72;
      this.gimbalRing.rotation.x = -0.52 + Math.cos(this.phase * 0.8) * 0.22;
      const gs = 1 + this.amplitude * 0.06;
      this.gimbalRing.scale.set(gs, gs, gs);
    }

    if (this.ensoRing) {
      this.ensoRing.rotation.z = this.phase * 1.15;
      this.ensoRing.rotation.y = Math.sin(this.phase * 0.9) * 0.5;
      const es = 1 + this.amplitude * 0.12;
      this.ensoRing.scale.set(es, es, es);
    }

    if (this.crystalCore && this.wireCage) {
      const spin = this.phase * 0.95;
      this.crystalCore.rotation.y = spin;
      this.crystalCore.rotation.x = spin * 0.55;
      this.wireCage.rotation.y = spin;
      this.wireCage.rotation.x = spin * 0.55;
      const cs = 1 + Math.sin(this.phase * 2.1) * 0.04 + this.amplitude * 0.22;
      this.crystalCore.scale.set(cs, cs, cs);
      this.wireCage.scale.set(cs, cs, cs);
    }

    if (this.sealSprite) {
      const ss = 0.84 + Math.sin(this.phase * 2.0) * 0.03 + this.amplitude * 0.16;
      this.sealSprite.scale.set(ss, ss, 1);
    }

    if (this.backdropDisc) {
      const mat = this.backdropDisc.material as THREE.MeshBasicMaterial;
      mat.opacity = 0.68 + this.amplitude * 0.14;
    }

    // Update 3D vortex particles rising like incense smoke
    if (this.particles) {
      const posAttr = this.particles.geometry.getAttribute(
        "position"
      ) as THREE.BufferAttribute;
      const arr = posAttr.array as Float32Array;
      const count = this.particleAngles.length;
      for (let i = 0; i < count; i++) {
        this.particleAngles[i] += dt * this.particleSpeeds[i] * pal.speedMult * 0.9;
        this.particleY[i] += dt * (pal.particleLift + this.amplitude * 0.55);
        if (this.particleY[i] > 1.15) {
          this.particleY[i] = -1.15;
        }
        const a = this.particleAngles[i];
        const r = this.particleRadii[i] * (1 + this.amplitude * 0.16);
        arr[i * 3] = Math.cos(a) * r;
        arr[i * 3 + 1] = this.particleY[i];
        arr[i * 3 + 2] = Math.sin(a) * r;
      }
      posAttr.needsUpdate = true;
    }

    this.renderer?.render(this.scene!, this.camera!);
    this.rafId = requestAnimationFrame(this.loop);
  };

  destroy(): void {
    this.destroyed = true;
    document.removeEventListener("visibilitychange", this.handleVisibility);
    if (this.rafId) {
      cancelAnimationFrame(this.rafId);
      this.rafId = 0;
    }
    this.fallback2d?.destroy();
    this.cleanupWebGL();
  }

  private cleanupWebGL(): void {
    for (const tex of this.disposedTextures) {
      tex.dispose();
    }
    this.disposedTextures = [];
    this.scene?.traverse((obj) => {
      if ((obj as THREE.Mesh).geometry) {
        (obj as THREE.Mesh).geometry.dispose();
      }
      const mat = (obj as THREE.Mesh).material;
      if (Array.isArray(mat)) {
        mat.forEach((m) => m.dispose());
      } else if (mat) {
        mat.dispose();
      }
    });
    this.renderer?.dispose();
    this.renderer = null;
  }
}
