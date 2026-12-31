import * as THREE from "three";
import type { VRM } from "@pixiv/three-vrm";
import type { AssistantState, AvatarMode } from "../shared/types";
import type { LipSyncFrame } from "./ttsPlayer";

interface InkPetal {
  x: number;
  y: number;
  vx: number;
  vy: number;
  size: number;
  rot: number;
  vrot: number;
  alpha: number;
  color: string;
}

const STATE_PALETTE: Record<AssistantState, { aura: string; ring: string; petal: string }> = {
  dormant: { aura: "rgba(156, 122, 60, 0.24)", ring: "rgba(156, 122, 60, 0.55)", petal: "rgba(218, 198, 160, 0.72)" },
  connecting: { aura: "rgba(209, 176, 110, 0.36)", ring: "rgba(209, 176, 110, 0.8)", petal: "rgba(235, 212, 160, 0.85)" },
  listening: { aura: "rgba(46, 129, 128, 0.38)", ring: "rgba(88, 184, 176, 0.88)", petal: "rgba(148, 218, 210, 0.82)" },
  speaking: { aura: "rgba(209, 160, 74, 0.42)", ring: "rgba(242, 196, 114, 0.92)", petal: "rgba(248, 216, 152, 0.9)" },
  acting: { aura: "rgba(184, 50, 39, 0.36)", ring: "rgba(220, 88, 72, 0.9)", petal: "rgba(232, 118, 102, 0.86)" },
  error: { aura: "rgba(184, 50, 39, 0.42)", ring: "rgba(184, 50, 39, 0.9)", petal: "rgba(200, 80, 70, 0.75)" },
  killed: { aura: "rgba(80, 74, 68, 0.28)", ring: "rgba(110, 104, 96, 0.65)", petal: "rgba(120, 114, 106, 0.55)" }
};

/**
 * AIRI-inspired interactive Guofeng desktop companion supporting:
 * 1. `maiden_25d` — Alpha-matted Guofeng Immortal Maiden with breathing, cursor tilt,
 *    aura halo, orbiting petals, emotion tinting, and 60fps audio lip-sync resonance.
 * 2. `vrm_3d` — Real Three.js `@pixiv/three-vrm` 3D character with true blendshape lip-sync
 *    (`aa/oh/ee`), natural eye blink, head lookAt, and emotion expressions!
 * 3. `orb_3d` — Classic 3D Armillary Sphere (managed externally).
 */
export class GuofengAvatarStage {
  private canvas: HTMLCanvasElement;
  private ctx: CanvasRenderingContext2D | null;
  private mode: AvatarMode = "maiden_25d";
  private state: AssistantState = "dormant";
  private emotion = "gentle";
  private lip: LipSyncFrame = { level: 0, aa: 0, oh: 0, ee: 0 };
  private smoothLip = 0;
  private smoothAa = 0;
  private smoothOh = 0;
  private smoothEe = 0;
  private pointerX = 0;
  private pointerY = 0;
  private smoothPx = 0;
  private smoothPy = 0;
  private maidenImg: HTMLImageElement | null = null;
  private maidenReady = false;
  private petals: InkPetal[] = [];
  private rafId = 0;
  private lastTs = 0;
  private timeSec = 0;

  // Optional 3D VRM runtime (Three.js + @pixiv/three-vrm)
  private vrmCanvas: HTMLCanvasElement | null = null;
  private vrmRenderer: THREE.WebGLRenderer | null = null;
  private vrmScene: THREE.Scene | null = null;
  private vrmCamera: THREE.PerspectiveCamera | null = null;
  private vrm: VRM | null = null;
  private blinkTimer = 3.0;
  private blinkPhase = 0;

  constructor(canvas: HTMLCanvasElement, vrmCanvas: HTMLCanvasElement | null) {
    this.canvas = canvas;
    this.vrmCanvas = vrmCanvas;
    this.ctx = canvas.getContext("2d");
    this.initPetals();
    this.loadMaidenImage();
    this.lastTs = performance.now();
    this.loop(this.lastTs);
  }

  private initPetals(): void {
    this.petals = [];
    for (let i = 0; i < 14; i++) {
      this.petals.push({
        x: Math.random() * 240,
        y: Math.random() * 290,
        vx: (Math.random() - 0.5) * 14,
        vy: -8 - Math.random() * 14,
        size: 2.2 + Math.random() * 3.8,
        rot: Math.random() * Math.PI * 2,
        vrot: (Math.random() - 0.5) * 2.1,
        alpha: 0.35 + Math.random() * 0.5,
        color: "rgba(218, 198, 160, 0.7)"
      });
    }
  }

  private loadMaidenImage(): void {
    const img = new Image();
    img.onload = () => {
      this.maidenImg = img;
      this.maidenReady = true;
    };
    img.onerror = () => {
      this.maidenReady = false;
    };
    img.src = new URL("./assets/tianji-maiden.png", import.meta.url).href;
  }

  setMode(mode: AvatarMode): void {
    this.mode = mode;
    this.canvas.classList.toggle("hidden", mode !== "maiden_25d");
    if (this.vrmCanvas) {
      this.vrmCanvas.classList.toggle("hidden", mode !== "vrm_3d");
    }
    if (mode === "vrm_3d") {
      this.ensureVrmScene();
    }
  }

  setState(state: AssistantState): void {
    this.state = state;
  }

  setEmotion(emotion?: string): void {
    if (!emotion) return;
    this.emotion = emotion.toLowerCase();
  }

  setLipSync(frame: LipSyncFrame): void {
    this.lip = frame;
  }

  setAmplitude(level: number): void {
    this.lip = {
      level,
      aa: level * 0.9,
      oh: level * 0.45,
      ee: level * 0.35
    };
  }

  setPointerTilt(nx: number, ny: number): void {
    this.pointerX = Math.max(-1, Math.min(1, nx));
    this.pointerY = Math.max(-1, Math.min(1, ny));
  }

  private ensureVrmScene(): void {
    if (this.vrmRenderer || !this.vrmCanvas) return;
    const renderer = new THREE.WebGLRenderer({
      canvas: this.vrmCanvas,
      alpha: true,
      antialias: true
    });
    renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
    renderer.setSize(220, 275, false);
    renderer.setClearColor(0x000000, 0);

    const scene = new THREE.Scene();
    const camera = new THREE.PerspectiveCamera(28, 220 / 275, 0.1, 20);
    camera.position.set(0, 1.36, 1.32);
    camera.lookAt(0, 1.28, 0);

    const key = new THREE.DirectionalLight(0xfff5e4, 1.6);
    key.position.set(1.2, 2.0, 2.0);
    scene.add(key);

    const fill = new THREE.AmbientLight(0xdbeee8, 0.95);
    scene.add(fill);

    const rim = new THREE.DirectionalLight(0xd1b06e, 0.65);
    rim.position.set(-1.5, 1.4, -1.0);
    scene.add(rim);

    this.vrmRenderer = renderer;
    this.vrmScene = scene;
    this.vrmCamera = camera;
  }

  async loadVrmFile(file: File): Promise<string> {
    this.ensureVrmScene();
    if (!this.vrmScene) throw new Error("Không khởi tạo được WebGL VRM.");
    const url = URL.createObjectURL(file);
    try {
      const [{ GLTFLoader }, { VRMLoaderPlugin }] = await Promise.all([
        import("three/examples/jsm/loaders/GLTFLoader.js"),
        import("@pixiv/three-vrm")
      ]);
      const loader = new GLTFLoader();
      loader.register((parser) => new VRMLoaderPlugin(parser));
      const gltf = await loader.loadAsync(url);
      const vrm = gltf.userData.vrm as VRM | undefined;
      if (!vrm) throw new Error("Tệp không phải định dạng VRM hợp lệ.");
      if (this.vrm) {
        this.vrmScene.remove(this.vrm.scene);
      }
      vrm.scene.rotation.y = Math.PI; // Face camera
      this.vrmScene.add(vrm.scene);
      this.vrm = vrm;
      this.setMode("vrm_3d");
      return file.name;
    } finally {
      URL.revokeObjectURL(url);
    }
  }

  hasVrmLoaded(): boolean {
    return this.vrm !== null;
  }

  private renderMaiden25D(dt: number): void {
    const ctx = this.ctx;
    if (!ctx) return;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const w = 220;
    const h = 275;
    if (this.canvas.width !== Math.round(w * dpr) || this.canvas.height !== Math.round(h * dpr)) {
      this.canvas.width = Math.round(w * dpr);
      this.canvas.height = Math.round(h * dpr);
    }
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, w, h);

    const pal = STATE_PALETTE[this.state] ?? STATE_PALETTE.dormant;
    const cx = w * 0.5;
    const cy = h * 0.52;
    const breath = Math.sin(this.timeSec * 1.9) * 0.014;
    const swayY = Math.sin(this.timeSec * 1.25) * 3.8;
    const talkBounce = this.smoothLip * 2.6;

    // 1. Guofeng Spiritual Halo behind maiden
    const haloRadius = 74 + this.smoothLip * 16 + Math.sin(this.timeSec * 2.2) * 3;
    const grad = ctx.createRadialGradient(cx, cy - 16, 12, cx, cy - 16, haloRadius + 24);
    grad.addColorStop(0, pal.aura);
    grad.addColorStop(0.65, "rgba(245, 239, 228, 0.06)");
    grad.addColorStop(1, "rgba(0,0,0,0)");
    ctx.fillStyle = grad;
    ctx.beginPath();
    ctx.arc(cx, cy - 16, haloRadius + 24, 0, Math.PI * 2);
    ctx.fill();

    // Rotating bronze astrolabe halo ring
    ctx.save();
    ctx.translate(cx + this.smoothPx * 4, cy - 18 + swayY * 0.5);
    ctx.rotate(this.timeSec * (this.state === "acting" ? 0.55 : 0.14));
    ctx.strokeStyle = pal.ring;
    ctx.lineWidth = 1.2;
    ctx.setLineDash([7, 5, 2, 5]);
    ctx.beginPath();
    ctx.arc(0, 0, haloRadius, 0, Math.PI * 2);
    ctx.stroke();
    ctx.setLineDash([]);
    ctx.restore();

    // 2. Render alpha-matted Guofeng Immortal Maiden with 2.5D parallax & breathing
    if (this.maidenReady && this.maidenImg) {
      const iw = this.maidenImg.naturalWidth || 1;
      const ih = this.maidenImg.naturalHeight || 1;
      const drawH = 248;
      const drawW = Math.min(212, (iw / ih) * drawH);

      ctx.save();
      ctx.translate(cx + this.smoothPx * 6.5, h - 10 + swayY - talkBounce);
      ctx.rotate(this.smoothPx * 0.032 + Math.sin(this.timeSec * 0.9) * 0.008);
      ctx.scale(1 + breath + this.smoothLip * 0.012, 1 + breath * 1.35 + this.smoothLip * 0.02);
      ctx.shadowColor = this.state === "speaking" ? "rgba(209, 176, 110, 0.45)" : "rgba(20, 18, 15, 0.36)";
      ctx.shadowBlur = this.state === "speaking" ? 18 : 12;
      ctx.drawImage(this.maidenImg, -drawW / 2, -drawH, drawW, drawH);

      // Soft bottom ink-mist fade so waist blends organically onto any desktop wallpaper
      ctx.globalCompositeOperation = "destination-out";
      const mask = ctx.createLinearGradient(0, -34, 0, 0);
      mask.addColorStop(0, "rgba(0,0,0,0)");
      mask.addColorStop(1, "rgba(0,0,0,1)");
      ctx.fillStyle = mask;
      ctx.fillRect(-drawW / 2 - 4, -36, drawW + 8, 40);
      ctx.globalCompositeOperation = "source-over";

      // ===== 2b. Natural Eye-Blinking (verified coords on 544x640 portrait) =====
      const blinkVal = this.blinkPhase > 0 ? Math.sin(this.blinkPhase * Math.PI) : 0;
      if (blinkVal > 0.04) {
        const eyes = [
          { x: 0.418, y: 0.312 },
          { x: 0.576, y: 0.312 }
        ];
        const eyeW = drawW * 0.072;
        const eyeH = drawH * 0.036;
        for (const eye of eyes) {
          const ex = -drawW / 2 + drawW * eye.x;
          const ey = -drawH + drawH * eye.y;
          ctx.save();
          ctx.translate(ex, ey);
          const lidGrad = ctx.createRadialGradient(0, 0, eyeH * 0.15, 0, 0, eyeW * 0.72);
          lidGrad.addColorStop(0, "rgba(249, 235, 219, 0.98)");
          lidGrad.addColorStop(0.78, "rgba(248, 232, 215, 0.92)");
          lidGrad.addColorStop(1, "rgba(248, 232, 215, 0)");
          ctx.fillStyle = lidGrad;
          ctx.beginPath();
          ctx.ellipse(0, 0, eyeW * 0.68, eyeH * (0.35 + blinkVal * 0.72), 0, 0, Math.PI * 2);
          ctx.fill();

          if (blinkVal > 0.35) {
            ctx.strokeStyle = `rgba(42, 30, 26, ${Math.min(0.9, blinkVal)})`;
            ctx.lineWidth = 1.45;
            ctx.lineCap = "round";
            ctx.beginPath();
            ctx.moveTo(-eyeW * 0.46, 0);
            ctx.quadraticCurveTo(0, eyeH * 0.35 * blinkVal, eyeW * 0.46, 0);
            ctx.stroke();
          }
          ctx.restore();
        }
      }

      // ===== 2c. Real 60fps Animated Mouth Lip-Sync (verified coords: cx=0.4945, cy=0.4094) =====
      const openAmt = Math.max(this.smoothAa, this.smoothLip * 0.85);
      if (openAmt > 0.035) {
        const mx = -drawW / 2 + drawW * 0.4945;
        const my = -drawH + drawH * 0.4094;
        const baseW = drawW * 0.068;
        const mouthW = baseW * (1.0 - this.smoothOh * 0.32 + this.smoothEe * 0.22);
        const mouthH = Math.min(drawH * 0.046, openAmt * baseW * 0.76);

        ctx.save();
        ctx.translate(mx, my);

        // Soft feathered porcelain skin mask seamlessly covering static closed mouth line
        const skinMask = ctx.createRadialGradient(0, 0, baseW * 0.1, 0, 0, baseW * 0.92);
        skinMask.addColorStop(0, "rgba(251, 236, 220, 0.98)");
        skinMask.addColorStop(0.68, "rgba(250, 235, 219, 0.9)");
        skinMask.addColorStop(1, "rgba(250, 235, 219, 0)");
        ctx.fillStyle = skinMask;
        ctx.beginPath();
        ctx.ellipse(0, 1, baseW * 0.86, Math.max(mouthH * 0.95, baseW * 0.56), 0, 0, Math.PI * 2);
        ctx.fill();

        // Warm interior mouth cavity
        ctx.fillStyle = "#622227";
        ctx.beginPath();
        ctx.ellipse(0, mouthH * 0.1, mouthW * 0.44, mouthH * 0.46, 0, 0, Math.PI * 2);
        ctx.fill();

        // Soft tongue glow at bottom of cavity
        if (mouthH > 2.6) {
          ctx.fillStyle = "rgba(182, 88, 90, 0.72)";
          ctx.beginPath();
          ctx.ellipse(0, mouthH * 0.32, mouthW * 0.28, mouthH * 0.2, 0, 0, Math.PI * 2);
          ctx.fill();
        }

        // Delicate ivory upper-teeth hint when mouth opens wider
        if (mouthH > 3.2) {
          ctx.fillStyle = "rgba(252, 246, 238, 0.88)";
          ctx.beginPath();
          ctx.ellipse(0, -mouthH * 0.16, mouthW * 0.31, Math.min(2.2, mouthH * 0.15), 0, 0, Math.PI);
          ctx.fill();
        }

        // Upper Cupid's bow lip (gongbi coral-vermilion)
        ctx.strokeStyle = "#cf6d56";
        ctx.lineWidth = 1.5;
        ctx.lineCap = "round";
        ctx.beginPath();
        ctx.moveTo(-mouthW * 0.48, -mouthH * 0.04);
        ctx.quadraticCurveTo(-mouthW * 0.18, -mouthH * 0.48, 0, -mouthH * 0.34);
        ctx.quadraticCurveTo(mouthW * 0.18, -mouthH * 0.48, mouthW * 0.48, -mouthH * 0.04);
        ctx.stroke();

        // Lower lip with soft gloss highlight
        ctx.strokeStyle = "#dc8168";
        ctx.lineWidth = 1.7;
        ctx.beginPath();
        ctx.moveTo(-mouthW * 0.4, mouthH * 0.24);
        ctx.quadraticCurveTo(0, mouthH * 0.62, mouthW * 0.4, mouthH * 0.24);
        ctx.stroke();

        ctx.restore();
      }
      ctx.restore();
    } else {
      // Elegant ink-wash silhouette placeholder while image loads
      ctx.fillStyle = pal.aura;
      ctx.beginPath();
      ctx.arc(cx, cy, 48, 0, Math.PI * 2);
      ctx.fill();
    }

    // 3. Orbiting ink-wash / jade petals
    for (const p of this.petals) {
      p.x += (p.vx + Math.sin(this.timeSec + p.rot) * 6) * dt;
      p.y += p.vy * dt * (this.state === "acting" ? 1.8 : 1.0);
      p.rot += p.vrot * dt;
      if (p.y < -10) {
        p.y = h + 8;
        p.x = 20 + Math.random() * (w - 40);
      }
      if (p.x < -10) p.x = w + 6;
      if (p.x > w + 10) p.x = -6;
      ctx.save();
      ctx.translate(p.x, p.y);
      ctx.rotate(p.rot);
      ctx.fillStyle = pal.petal;
      ctx.globalAlpha = p.alpha * (0.65 + this.smoothLip * 0.35);
      ctx.beginPath();
      ctx.ellipse(0, 0, p.size, p.size * 0.45, 0, 0, Math.PI * 2);
      ctx.fill();
      ctx.restore();
    }
  }

  private renderVrm3D(dt: number): void {
    if (!this.vrmRenderer || !this.vrmScene || !this.vrmCamera) return;
    const vrm = this.vrm;
    if (vrm) {
      // 1. Natural eye blink (driven centrally in loop)
      const blinkVal = this.blinkPhase > 0 ? Math.sin(this.blinkPhase * Math.PI) : 0;

      // 2. Real-time formant lip-sync on VRM blendshapes!
      const expr = vrm.expressionManager;
      if (expr) {
        expr.setValue("aa", this.lip.aa);
        expr.setValue("oh", this.lip.oh * 0.8);
        expr.setValue("ee", this.lip.ee * 0.65);
        expr.setValue("blink", blinkVal);
        expr.setValue("happy", this.emotion === "happy" || this.emotion === "proud" ? 0.6 : 0.0);
        expr.setValue("relaxed", this.emotion === "gentle" ? 0.45 : 0.0);
        expr.setValue("surprised", this.emotion === "curious" ? 0.35 : 0.0);
      }

      // 3. Subtle head tracking following pointer + breathing
      const head = vrm.humanoid?.getNormalizedBoneNode("head");
      if (head) {
        head.rotation.y = this.smoothPx * 0.28;
        head.rotation.x = -this.smoothPy * 0.16 + Math.sin(this.timeSec * 1.4) * 0.025;
      }
      vrm.scene.position.y = Math.sin(this.timeSec * 1.7) * 0.012;
      vrm.update(dt);
    }
    this.vrmRenderer.render(this.vrmScene, this.vrmCamera);
  }

  private loop = (ts: number): void => {
    const dt = Math.min(0.05, Math.max(0.001, (ts - this.lastTs) / 1000));
    this.lastTs = ts;
    this.timeSec += dt;

    this.smoothPx += (this.pointerX - this.smoothPx) * 0.1;
    this.smoothPy += (this.pointerY - this.smoothPy) * 0.1;
    this.smoothLip += (this.lip.level - this.smoothLip) * 0.34;
    this.smoothAa += (this.lip.aa - this.smoothAa) * 0.42;
    this.smoothOh += (this.lip.oh - this.smoothOh) * 0.36;
    this.smoothEe += (this.lip.ee - this.smoothEe) * 0.36;

    // Advance natural eye-blink timer for BOTH 2.5D Maiden and 3D VRM modes
    this.blinkTimer -= dt;
    if (this.blinkTimer <= 0) {
      this.blinkPhase = 1.0;
      this.blinkTimer = 2.8 + Math.random() * 3.0;
    }
    this.blinkPhase = Math.max(0, this.blinkPhase - dt * 5.8);

    if (this.mode === "maiden_25d") {
      this.renderMaiden25D(dt);
    } else if (this.mode === "vrm_3d") {
      this.renderVrm3D(dt);
    }
    this.rafId = requestAnimationFrame(this.loop);
  };

  destroy(): void {
    if (this.rafId) cancelAnimationFrame(this.rafId);
    this.vrmRenderer?.dispose();
  }
}
