class XianxiaSfx {
  private ctx: AudioContext | null = null;
  public enabled = true;

  private ensureContext(): AudioContext | null {
    if (!this.enabled) return null;
    if (!this.ctx) {
      const AudioCtx =
        window.AudioContext ||
        (window as unknown as { webkitAudioContext: typeof AudioContext })
          .webkitAudioContext;
      if (!AudioCtx) return null;
      this.ctx = new AudioCtx();
    }
    if (this.ctx.state === "suspended") {
      void this.ctx.resume();
    }
    return this.ctx;
  }

  private playTone(
    freq: number,
    startOffset: number,
    duration: number,
    gainPeak: number,
    type: OscillatorType = "sine"
  ): void {
    const ctx = this.ensureContext();
    if (!ctx) return;
    const now = ctx.currentTime + startOffset;
    const osc = ctx.createOscillator();
    const gain = ctx.createGain();
    osc.type = type;
    osc.frequency.setValueAtTime(freq, now);

    gain.gain.setValueAtTime(0.0001, now);
    gain.gain.exponentialRampToValueAtTime(gainPeak, now + 0.015);
    gain.gain.exponentialRampToValueAtTime(0.0001, now + duration);

    osc.connect(gain);
    gain.connect(ctx.destination);
    osc.start(now);
    osc.stop(now + duration + 0.02);
  }

  /** Rising pentatonic jade chime (D5, F#5, A5, D6) */
  playAwaken(): void {
    this.playTone(587.33, 0, 0.55, 0.055, "sine");
    this.playTone(739.99, 0.07, 0.55, 0.048, "sine");
    this.playTone(880.0, 0.14, 0.65, 0.045, "sine");
    this.playTone(1174.66, 0.22, 0.85, 0.036, "triangle");
  }

  /** Crisp jade ping when highlighting or acting on screen */
  playActionPulse(): void {
    this.playTone(987.77, 0, 0.28, 0.04, "sine");
    this.playTone(1479.98, 0.02, 0.22, 0.02, "triangle");
  }

  /** Resonant bronze temple bell for confirmation seal */
  playConfirmBell(): void {
    this.playTone(293.66, 0, 1.35, 0.08, "sine");
    this.playTone(587.33, 0, 0.95, 0.03, "triangle");
    this.playTone(875.0, 0, 0.65, 0.018, "sine");
  }

  /** Low descending seal chime when kill-switch trips */
  playKillSeal(): void {
    this.playTone(392.0, 0, 0.35, 0.06, "triangle");
    this.playTone(261.63, 0.1, 0.55, 0.065, "sine");
  }

  /** Soft fading guqin harmonic on rest */
  playRest(): void {
    this.playTone(587.33, 0, 0.5, 0.04, "sine");
    this.playTone(440.0, 0.1, 0.65, 0.035, "sine");
  }
}

export const sfx = new XianxiaSfx();
