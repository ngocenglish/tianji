import type { HighlightPayload } from "../shared/types";

interface ActiveHighlight extends HighlightPayload {
  createdAt: number;
}

interface BurstParticle {
  x: number;
  y: number;
  vx: number;
  vy: number;
  size: number;
  rot: number;
  vRot: number;
  life: number;
  maxLife: number;
  kind: "ink" | "gold" | "petal";
}

/**
 * Full-screen click-through 3D-projected Thủy Mặc overlay canvas.
 * Renders foreshortened 3D perspective Bagua/Enso ink-wash stamps, plum-blossom & gold-dust bursts,
 * Xuan-paper bamboo-slip labels, and dramatic Cinnabar seal stamp on Kill-Switch.
 */
export class OverlayCanvas {
  private canvas: HTMLCanvasElement;
  private ctx: CanvasRenderingContext2D;
  private highlights: ActiveHighlight[] = [];
  private particles: BurstParticle[] = [];
  private visionActive = false;
  private killFlashUntil = 0;
  private rafId = 0;
  private lastTs = 0;

  constructor(canvas: HTMLCanvasElement) {
    this.canvas = canvas;
    const context = canvas.getContext("2d");
    if (!context) {
      throw new Error("Không thể khởi tạo overlay canvas.");
    }
    this.ctx = context;
    this.resize();
    window.addEventListener("resize", this.resize);
    this.lastTs = performance.now();
    this.loop(this.lastTs);
  }

  private resize = (): void => {
    const dpr = window.devicePixelRatio || 1;
    this.canvas.width = Math.floor(window.innerWidth * dpr);
    this.canvas.height = Math.floor(window.innerHeight * dpr);
    this.canvas.style.width = `${window.innerWidth}px`;
    this.canvas.style.height = `${window.innerHeight}px`;
    this.ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  };

  setVisionActive(active: boolean): void {
    this.visionActive = active;
  }

  triggerKillFlash(): void {
    this.killFlashUntil = performance.now() + 950;
  }

  emitBurst(x: number, y: number, count = 14, isWarn = false): void {
    for (let i = 0; i < count; i++) {
      const a = (Math.PI * 2 * i) / count + (Math.random() - 0.5) * 0.4;
      const spd = 28 + Math.random() * 54;
      const kind: BurstParticle["kind"] = isWarn
        ? "petal"
        : i % 3 === 0
        ? "petal"
        : i % 3 === 1
        ? "gold"
        : "ink";
      this.particles.push({
        x,
        y,
        vx: Math.cos(a) * spd,
        vy: Math.sin(a) * spd - 24,
        size: kind === "petal" ? 3.5 + Math.random() * 2.5 : 1.8 + Math.random() * 2.2,
        rot: Math.random() * Math.PI * 2,
        vRot: (Math.random() - 0.5) * 4,
        life: 0,
        maxLife: 0.75 + Math.random() * 0.55,
        kind
      });
    }
    if (this.particles.length > 64) {
      this.particles.splice(0, this.particles.length - 64);
    }
  }

  addHighlight(payload: HighlightPayload): void {
    this.highlights.push({
      ...payload,
      createdAt: performance.now()
    });
    this.emitBurst(payload.x, payload.y, 14, payload.style === "warn");
  }

  destroy(): void {
    window.removeEventListener("resize", this.resize);
    if (this.rafId) cancelAnimationFrame(this.rafId);
  }

  private loop = (now: number): void => {
    const dt = Math.min(0.05, Math.max(0.001, (now - this.lastTs) / 1000));
    this.lastTs = now;

    this.highlights = this.highlights.filter(
      (h) => now - h.createdAt < h.durationMs
    );

    for (const p of this.particles) {
      p.life += dt;
      p.x += p.vx * dt + Math.sin(p.life * 6 + p.rot) * 14 * dt;
      p.y += p.vy * dt;
      p.vx *= 0.96;
      p.vy *= 0.96;
      p.rot += p.vRot * dt;
    }
    this.particles = this.particles.filter((p) => p.life < p.maxLife);

    this.draw(now);
    this.rafId = requestAnimationFrame(this.loop);
  };

  private draw(now: number): void {
    const { ctx } = this;
    const w = window.innerWidth;
    const h = window.innerHeight;
    ctx.clearRect(0, 0, w, h);

    // Subtle celadon-ink Hồi Văn corner brackets when Thiên Nhãn (Screen Vision) is active
    if (this.visionActive) {
      const pulse = 0.48 + Math.sin(now / 450) * 0.22;
      ctx.save();
      ctx.strokeStyle = `rgba(46, 89, 91, ${pulse})`;
      ctx.lineWidth = 3;
      ctx.lineCap = "round";
      const len = 36;
      const pad = 12;

      ctx.beginPath();
      ctx.moveTo(pad, pad + len);
      ctx.lineTo(pad, pad);
      ctx.lineTo(pad + len, pad);

      ctx.moveTo(w - pad - len, pad);
      ctx.lineTo(w - pad, pad);
      ctx.lineTo(w - pad, pad + len);

      ctx.moveTo(pad, h - pad - len);
      ctx.lineTo(pad, h - pad);
      ctx.lineTo(pad + len, h - pad);

      ctx.moveTo(w - pad - len, h - pad);
      ctx.lineTo(w - pad, h - pad);
      ctx.lineTo(w - pad, h - pad - len);
      ctx.stroke();
      ctx.restore();
    }

    // Active 3D-projected Thủy Mặc Spirit Array stamps
    for (const item of this.highlights) {
      const age = now - item.createdAt;
      const t = Math.min(1, age / item.durationMs);
      const entry = 1 - Math.pow(1 - Math.min(1, age / 340), 3);
      const fadeOut = t > 0.72 ? (1 - t) / 0.28 : 1;
      const alpha = Math.min(1, age / 140) * fadeOut;

      const isWarn = item.style === "warn";
      const brushColor = isWarn ? "#b83227" : "#191816";
      const bronzeColor = isWarn ? "#942219" : "#9c7a3c";
      const sealColor = "#b83227";

      // 3D perspective foreshortening eases from tilted ellipse toward upright seal
      const tiltScaleY = 0.48 + entry * 0.30;

      ctx.save();
      ctx.translate(item.x, item.y);
      ctx.globalAlpha = alpha;

      // Grounded ink-wash shadow ripple
      ctx.save();
      ctx.scale(1, tiltScaleY);
      const rippleR = 20 + ((age / 580) % 1) * 52;
      ctx.strokeStyle = isWarn ? "rgba(184, 50, 39, 0.42)" : "rgba(25, 24, 22, 0.3)";
      ctx.lineWidth = 2.4;
      ctx.beginPath();
      ctx.arc(0, 0, rippleR, 0, Math.PI * 2);
      ctx.stroke();

      // Rotating outer calligraphic Enso brush ring in 3D plane
      ctx.save();
      ctx.rotate(now / 700);
      const mainR = (item.style === "click" ? 30 : 38) * (0.75 + entry * 0.25);
      ctx.strokeStyle = brushColor;
      ctx.lineWidth = 4.0;
      ctx.lineCap = "round";
      ctx.beginPath();
      ctx.arc(0, 0, mainR, 0.42, Math.PI * 2 - 0.14);
      ctx.stroke();

      // 4 antique bronze cardinal diamonds
      for (let i = 0; i < 4; i++) {
        const a = (Math.PI / 2) * i;
        ctx.fillStyle = bronzeColor;
        ctx.beginPath();
        ctx.arc(Math.cos(a) * (mainR + 7), Math.sin(a) * (mainR + 7), 3.0, 0, Math.PI * 2);
        ctx.fill();
      }
      ctx.restore();

      // Counter-rotating inner antique-bronze dashed rune ring
      ctx.save();
      ctx.rotate(-now / 520);
      ctx.strokeStyle = bronzeColor;
      ctx.lineWidth = 1.6;
      ctx.setLineDash([7, 5]);
      ctx.beginPath();
      ctx.arc(0, 0, mainR - 10, 0, Math.PI * 2);
      ctx.stroke();
      ctx.setLineDash([]);
      ctx.restore();

      ctx.restore(); // end 3D plane

      // Levitating center Cinnabar chop bead
      const levY = -4 - Math.sin(age / 240) * 3;
      ctx.fillStyle = sealColor;
      ctx.beginPath();
      ctx.arc(0, levY, 4.8, 0, Math.PI * 2);
      ctx.fill();
      ctx.strokeStyle = "#f7f2e8";
      ctx.lineWidth = 1.4;
      ctx.stroke();

      // Floating Xuan-paper calligraphy label tag with tapered brush underline
      if (item.label) {
        ctx.font = "600 12px 'Be Vietnam Pro', 'Noto Serif', 'Segoe UI Variable Text', sans-serif";
        const metrics = ctx.measureText(item.label);
        const padX = 10;
        const sealDotSpace = 13;
        const tagW = metrics.width + padX * 2 + sealDotSpace;
        const tagH = 26;
        const offsetX = item.x + 54 + tagW > w ? -(54 + tagW) : 54;
        const offsetY = -tagH / 2 - 4;

        ctx.fillStyle = "rgba(246, 241, 231, 0.96)";
        ctx.strokeStyle = "#23211e";
        ctx.lineWidth = 1.25;
        ctx.beginPath();
        ctx.roundRect(offsetX, offsetY, tagW, tagH, 4);
        ctx.fill();
        ctx.stroke();

        // Antique bronze bottom brush accent
        ctx.fillStyle = bronzeColor;
        ctx.fillRect(offsetX + 4, offsetY + tagH - 2, tagW - 8, 2);

        // Tiny Cinnabar chop mark
        ctx.fillStyle = sealColor;
        ctx.fillRect(offsetX + padX, offsetY + 9, 8, 8);

        ctx.fillStyle = "#191816";
        ctx.textAlign = "left";
        ctx.textBaseline = "middle";
        ctx.fillText(item.label, offsetX + padX + sealDotSpace, offsetY + tagH / 2);
      }

      ctx.restore();
    }

    // Drifting ink, gold-dust, and plum-blossom petal particles
    for (const p of this.particles) {
      const a = 1 - p.life / p.maxLife;
      ctx.save();
      ctx.translate(p.x, p.y);
      ctx.rotate(p.rot);
      ctx.globalAlpha = a * 0.85;
      if (p.kind === "petal") {
        ctx.fillStyle = "#c94135";
        ctx.beginPath();
        ctx.ellipse(0, 0, p.size, p.size * 0.52, 0, 0, Math.PI * 2);
        ctx.fill();
      } else if (p.kind === "gold") {
        ctx.fillStyle = "#c99d4a";
        ctx.beginPath();
        ctx.arc(0, 0, p.size * 0.72, 0, Math.PI * 2);
        ctx.fill();
      } else {
        ctx.fillStyle = "#1b1a18";
        ctx.beginPath();
        ctx.arc(0, 0, p.size * 0.65, 0, Math.PI * 2);
        ctx.fill();
      }
      ctx.restore();
    }

    // Dramatic Cinnabar border sweep & zooming 封 seal stamp on Kill-Switch
    if (now < this.killFlashUntil) {
      const rem = (this.killFlashUntil - now) / 950;
      ctx.save();
      ctx.strokeStyle = `rgba(184, 50, 39, ${rem * 0.88})`;
      ctx.lineWidth = 8;
      ctx.strokeRect(4, 4, w - 8, h - 8);

      const scale = 1.45 - Math.min(1, (1 - rem) * 3.5) * 0.45;
      ctx.translate(w / 2, 118);
      ctx.scale(scale, scale);
      ctx.globalAlpha = Math.min(1, rem * 1.4);
      ctx.fillStyle = "#b83227";
      ctx.beginPath();
      ctx.roundRect(-36, -36, 72, 72, 8);
      ctx.fill();
      ctx.strokeStyle = "#f7f2e8";
      ctx.lineWidth = 2.5;
      ctx.beginPath();
      ctx.roundRect(-28, -28, 56, 56, 5);
      ctx.stroke();
      ctx.fillStyle = "#f7f2e8";
      ctx.font = "400 42px 'Ma Shan Zheng', 'Noto Serif SC', 'SimSun', serif";
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";
      ctx.fillText("封", 0, 2);
      ctx.restore();
    }
  }
}
