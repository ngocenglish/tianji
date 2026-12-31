import type { Armillary3DOrb } from "./armillary3d";
import type { GuofengAvatarStage } from "./guofengAvatar";

export interface OrbInteractionDeps {
  orbContainer: HTMLDivElement;
  scrollStage: HTMLDivElement;
  scrollDrawer: HTMLElement;
  confirmModal: HTMLDivElement;
  astrolabe: Armillary3DOrb;
  avatarStage: GuofengAvatarStage | null;
  onOrbTap: () => void;
}

export interface OrbInteractionController {
  updateIgnoreMouse: () => void;
  resetHoverZones: () => void;
}

export function setupOrbInteraction(deps: OrbInteractionDeps): OrbInteractionController {
  const {
    orbContainer,
    scrollStage,
    scrollDrawer,
    confirmModal,
    astrolabe,
    avatarStage,
    onOrbTap
  } = deps;

  let hoveredZones = 0;
  let leaveTimer: number | null = null;
  let isDraggingOrb = false;

  const updateIgnoreMouse = (): void => {
    const modalOpen = !confirmModal.classList.contains("hidden");
    const shouldCapture = hoveredZones > 0 || isDraggingOrb || modalOpen;
    window.tianji.setIgnoreMouseEvents(!shouldCapture);
  };

  document.querySelectorAll(".interactive-zone").forEach((zone) => {
    zone.addEventListener("mouseenter", () => {
      if (leaveTimer !== null) {
        window.clearTimeout(leaveTimer);
        leaveTimer = null;
      }
      hoveredZones += 1;
      updateIgnoreMouse();
    });
    zone.addEventListener("mouseleave", () => {
      hoveredZones = Math.max(0, hoveredZones - 1);
      if (hoveredZones === 0) {
        leaveTimer = window.setTimeout(() => {
          leaveTimer = null;
          updateIgnoreMouse();
        }, 90);
      }
    });
  });

  // Orb click + drag
  let dragStartX = 0;
  let dragStartY = 0;
  let orbStartLeft = 0;
  let orbStartTop = 0;
  let dragMoved = false;

  orbContainer.addEventListener("pointerdown", (e) => {
    if ((e.target as HTMLElement).id === "drawer-toggle-btn") return;
    isDraggingOrb = true;
    dragMoved = false;
    dragStartX = e.clientX;
    dragStartY = e.clientY;
    const rect = orbContainer.getBoundingClientRect();
    orbStartLeft = rect.left;
    orbStartTop = rect.top;
    orbContainer.setPointerCapture(e.pointerId);
    updateIgnoreMouse();
  });

  orbContainer.addEventListener("pointermove", (e) => {
    if (!isDraggingOrb) {
      const rect = orbContainer.getBoundingClientRect();
      const nx = (e.clientX - (rect.left + rect.width / 2)) / (rect.width / 2);
      const ny = (e.clientY - (rect.top + rect.height / 2)) / (rect.height / 2);
      astrolabe.setPointerTilt(nx, ny);
      avatarStage?.setPointerTilt(nx, ny);
      return;
    }
    const dx = e.clientX - dragStartX;
    const dy = e.clientY - dragStartY;
    if (Math.hypot(dx, dy) > 5) dragMoved = true;
    const nextLeft = Math.max(12, Math.min(window.innerWidth - 158, orbStartLeft + dx));
    const nextTop = Math.max(12, Math.min(window.innerHeight - 168, orbStartTop + dy));
    orbContainer.style.left = `${nextLeft}px`;
    orbContainer.style.top = `${nextTop}px`;
    orbContainer.style.right = "auto";
    orbContainer.style.bottom = "auto";
  });

  orbContainer.addEventListener("pointerleave", () => {
    astrolabe.setPointerTilt(0, 0);
  });

  orbContainer.addEventListener("pointerup", (e) => {
    if (!isDraggingOrb) return;
    isDraggingOrb = false;
    orbContainer.releasePointerCapture(e.pointerId);
    updateIgnoreMouse();
    if (!dragMoved) {
      onOrbTap();
    }
  });

  // Subtle 3D tilt + paper sheen tracking on the Xuan-paper scroll
  let scrollInputFocused = false;
  scrollDrawer.addEventListener("focusin", (e) => {
    const tag = (e.target as HTMLElement)?.tagName;
    if (tag === "INPUT" || tag === "SELECT" || tag === "TEXTAREA") {
      scrollInputFocused = true;
      scrollDrawer.style.setProperty("--tilt-x", "0deg");
      scrollDrawer.style.setProperty("--tilt-y", "0deg");
    }
  });
  scrollDrawer.addEventListener("focusout", () => {
    scrollInputFocused = false;
  });
  scrollStage.addEventListener("pointermove", (e) => {
    if (scrollInputFocused) return;
    const rect = scrollDrawer.getBoundingClientRect();
    const px = (e.clientX - rect.left) / Math.max(1, rect.width);
    const py = (e.clientY - rect.top) / Math.max(1, rect.height);
    const rx = (0.5 - py) * 4.4;
    const ry = (px - 0.5) * 4.4;
    scrollDrawer.style.setProperty("--tilt-x", `${rx.toFixed(2)}deg`);
    scrollDrawer.style.setProperty("--tilt-y", `${ry.toFixed(2)}deg`);
    scrollDrawer.style.setProperty("--sheen-x", `${Math.round(px * 100)}%`);
    scrollDrawer.style.setProperty("--sheen-y", `${Math.round(py * 100)}%`);
  });
  scrollStage.addEventListener("pointerleave", () => {
    scrollDrawer.style.setProperty("--tilt-x", "0deg");
    scrollDrawer.style.setProperty("--tilt-y", "0deg");
  });

  // Ink-bleed ripple micro-interaction on Guofeng buttons
  document.addEventListener("click", (e) => {
    const btn = (e.target as HTMLElement)?.closest(
      ".pill-btn, .tab-btn, .icon-btn, .send-btn"
    ) as HTMLElement | null;
    if (!btn || (btn as HTMLButtonElement).disabled) return;
    const rect = btn.getBoundingClientRect();
    const size = Math.max(rect.width, rect.height) * 0.9;
    const ripple = document.createElement("span");
    ripple.className = "ink-ripple";
    ripple.style.width = `${size}px`;
    ripple.style.height = `${size}px`;
    ripple.style.left = `${e.clientX - rect.left - size / 2}px`;
    ripple.style.top = `${e.clientY - rect.top - size / 2}px`;
    btn.appendChild(ripple);
    window.setTimeout(() => ripple.remove(), 600);
  });

  return {
    updateIgnoreMouse,
    resetHoverZones: () => {
      hoveredZones = 0;
      updateIgnoreMouse();
    }
  };
}
