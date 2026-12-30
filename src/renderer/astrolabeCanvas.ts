import type { AssistantState } from "../shared/types";

interface InkMote {
  angle: number;
  radius: number;
  speed: number;
  size: number;
  alpha: number;
}

/**
 * Thủy Mặc (Chinese Ink-Wash Painting) Enso Medallion Orb.
 * Warm Xuan rice paper + organic variable-width Enso brush ring + Cinnabar chop seal.
 */
export class AstrolabeCanvas {
  private canvas: HTMLCanvasElement;
  private ctx: CanvasRenderingContext2D;
  private state: AssistantState = "dormant";
  private amplitude = 0;
  private phase = 0;
  private rafId = 0;
  private lastTs = 0;
  private motes: InkMote[];

  constructor(canvas: HTMLCanvasElement) {
    this.canvas = canvas;
    const context = canvas.getContext("2d");
    if (!context) {
      throw new Error("Không thể khởi tạo 2D canvas cho ấn Thủy Mặc.");
    }
    this.ctx = context;

    this.motes = Array.from({ length: 12 }, (_, i) => ({
      angle: (Math.PI * 2 * i) / 12,
      radius: 62 + (i % 4) * 10,
      speed: 0.28 + (i % 4) * 0.11,
      size: 1.8 + (i % 3) * 1.1,
      alpha: 0.18 + (i % 3) * 0.11
    }));

    this.lastTs = performance.now();
    this.loop(this.lastTs);
  }

  setState(next: AssistantState): void {
    this.state = next;
  }

  setAmplitude(value: number): void {
    const clamped = Math.max(0, Math.min(1, Number.isFinite(value) ? value : 0));
    this.amplitude = this.amplitude * 0.72 + clamped * 0.28;
  }

  destroy(): void {
    if (this.rafId) cancelAnimationFrame(this.rafId);
  }

  private palette(): {
    brush: string;
    mist: string;
    seal: string;
    speedMult: number;
  } {
    switch (this.state) {
      case "connecting":
        return {
          brush: "#242424",
          mist: "rgba(51, 92, 94, 0.26)",
          seal: "#b83227",
          speedMult: 2.0
        };
      case "listening":
        return {
          brush: "#264d4f",
          mist: "rgba(51, 92, 94, 0.30)",
          seal: "#b83227",
          speedMult: 1.35
        };
      case "speaking":
        return {
          brush: "#1f4547",
          mist: "rgba(51, 92, 94, 0.38)",
          seal: "#c43528",
          speedMult: 2.2
        };
      case "acting":
        return {
          brush: "#171717",
          mist: "rgba(24, 24, 24, 0.30)",
          seal: "#c93529",
          speedMult: 2.9
        };
      case "killed":
      case "error":
        return {
          brush: "#8d241c",
          mist: "rgba(184, 50, 39, 0.28)",
          seal: "#941e15",
          speedMult: 0.32
        };
      default:
        return {
          brush: "#1e1d1b",
          mist: "rgba(32, 34, 34, 0.16)",
          seal: "#b83227",
          speedMult: 0.45
        };
    }
  }

  private loop = (ts: number): void => {
    const dt = Math.min(0.05, Math.max(0.001, (ts - this.lastTs) / 1000));
    this.lastTs = ts;
    const pal = this.palette();
    this.phase += dt * pal.speedMult;
    this.amplitude *= Math.pow(0.25, dt);

    this.draw(pal);
    this.rafId = requestAnimationFrame(this.loop);
  };

  private drawEnsoRing(
    cx: number,
    cy: number,
    baseRadius: number,
    rotation: number,
    color: string
  ): void {
    const { ctx } = this;
    const segments = 56;
    const gap = 0.42;
    const span = Math.PI * 2 - gap;

    ctx.save();
    ctx.translate(cx, cy);
    ctx.rotate(rotation);
    ctx.strokeStyle = color;
    ctx.lineCap = "round";

    for (let i = 0; i < segments; i++) {
      const t0 = i / segments;
      const t1 = (i + 1) / segments;
      const a0 = gap + t0 * span;
      const a1 = gap + t1 * span;
      const taper = Math.min(1, t0 / 0.14) * Math.min(1, (1 - t0) / 0.24);
      const swell = 0.65 + 0.45 * Math.sin(t0 * Math.PI * 1.15);
      const r0 = baseRadius + Math.sin(a0 * 2) * 2.2;
      const r1 = baseRadius + Math.sin(a1 * 2) * 2.2;

      ctx.lineWidth = 2.6 + taper * swell * 9.5;
      ctx.globalAlpha = 0.35 + taper * 0.58;
      ctx.beginPath();
      ctx.moveTo(Math.cos(a0) * r0, Math.sin(a0) * r0);
      ctx.lineTo(Math.cos(a1) * r1, Math.sin(a1) * r1);
      ctx.stroke();
    }

    // Secondary hairline dry-brush echo arc
    ctx.globalAlpha = 0.28;
    ctx.lineWidth = 1.6;
    ctx.beginPath();
    ctx.arc(0, 0, baseRadius - 14, gap + 0.5, Math.PI * 2 - 0.35);
    ctx.stroke();

    ctx.restore();
  }

  private draw(pal: { brush: string; mist: string; seal: string; speedMult: number }): void {
    const { ctx, canvas } = this;
    const w = canvas.width;
    const h = canvas.height;
    const cx = w / 2;
    const cy = h / 2;

    ctx.clearRect(0, 0, w, h);

    // Outer diluted ink-wash diffusion halo reacting to voice amplitude
    const haloR = 96 + this.amplitude * 19;
    const halo = ctx.createRadialGradient(cx, cy, 42, cx, cy, haloR);
    halo.addColorStop(0, pal.mist);
    halo.addColorStop(0.65, "rgba(35, 34, 32, 0.08)");
    halo.addColorStop(1, "rgba(35, 34, 32, 0)");
    ctx.fillStyle = halo;
    ctx.beginPath();
    ctx.arc(cx, cy, haloR, 0, Math.PI * 2);
    ctx.fill();

    // Warm Xuan rice-paper medallion
    const paperGrad = ctx.createRadialGradient(cx - 10, cy - 12, 8, cx, cy, 88);
    paperGrad.addColorStop(0, "rgba(251, 247, 239, 0.96)");
    paperGrad.addColorStop(0.76, "rgba(241, 235, 222, 0.94)");
    paperGrad.addColorStop(1, "rgba(220, 211, 194, 0.90)");
    ctx.fillStyle = paperGrad;
    ctx.beginPath();
    ctx.arc(cx, cy, 88, 0, Math.PI * 2);
    ctx.fill();

    // Subtle mountain-mist ink wash curve inside lower half
    ctx.save();
    ctx.beginPath();
    ctx.arc(cx, cy, 86, 0, Math.PI * 2);
    ctx.clip();
    ctx.fillStyle = "rgba(44, 62, 64, 0.11)";
    ctx.beginPath();
    ctx.moveTo(cx - 90, cy + 90);
    ctx.lineTo(cx - 90, cy + 28);
    ctx.quadraticCurveTo(cx - 35, cy + 4, cx + 10, cy + 32);
    ctx.quadraticCurveTo(cx + 52, cy + 52, cx + 90, cy + 20);
    ctx.lineTo(cx + 90, cy + 90);
    ctx.closePath();
    ctx.fill();
    ctx.restore();

    // Expanding ink-diffusion ripple when speaking / listening
    if (this.amplitude > 0.04) {
      ctx.save();
      const ripR = 46 + ((this.phase * 28) % 42) + this.amplitude * 10;
      ctx.strokeStyle = pal.brush;
      ctx.lineWidth = 1.6;
      ctx.globalAlpha = Math.max(0, 0.28 * this.amplitude);
      ctx.beginPath();
      ctx.arc(cx, cy, ripR, 0, Math.PI * 2);
      ctx.stroke();
      ctx.restore();
    }

    // Rotating organic Enso calligraphic ring
    this.drawEnsoRing(cx, cy, 74 + this.amplitude * 2.5, this.phase * 0.36, pal.brush);

    // Subtle orbiting ink-drop motes
    for (const mote of this.motes) {
      const a = mote.angle - this.phase * mote.speed;
      const r = mote.radius + Math.sin(this.phase * 1.6 + mote.angle) * 4 + this.amplitude * 6;
      const px = cx + Math.cos(a) * r;
      const py = cy + Math.sin(a) * r;
      ctx.fillStyle = pal.brush;
      ctx.globalAlpha = mote.alpha;
      ctx.beginPath();
      ctx.arc(px, py, mote.size, 0, Math.PI * 2);
      ctx.fill();
    }
    ctx.globalAlpha = 1;

    // Central Cinnabar red square chop seal (天机)
    const sealSize = 52 + this.amplitude * 6;
    const half = sealSize / 2;
    ctx.save();
    ctx.translate(cx, cy);
    ctx.fillStyle = pal.seal;
    ctx.beginPath();
    ctx.roundRect(-half, -half, sealSize, sealSize, 6);
    ctx.fill();

    // Subtle carved inner ivory frame
    ctx.strokeStyle = "rgba(247, 242, 232, 0.72)";
    ctx.lineWidth = 1.6;
    ctx.beginPath();
    ctx.roundRect(-half + 4.5, -half + 4.5, sealSize - 9, sealSize - 9, 3);
    ctx.stroke();

    // Glyph 天机 in warm rice-paper ivory
    ctx.fillStyle = "#f7f2e8";
    ctx.font = "400 20px 'Ma Shan Zheng', 'Noto Serif SC', 'SimSun', serif";
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillText("天机", 0, 1);
    ctx.restore();
  }
}
