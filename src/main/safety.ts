import { screen } from "electron";
import type { SafetyStatus } from "../shared/types";
import {
  KillSwitchController,
  classifyCommand,
  normalizedToScreen
} from "./safetyCore";

export { classifyCommand, normalizedToScreen };

const controller = new KillSwitchController();

export function isKilled(): boolean {
  return controller.isKilled();
}

export function getSafetyStatus(): SafetyStatus {
  return controller.getStatus();
}

export function tripKillSwitch(reason: string): SafetyStatus {
  return controller.tripKillSwitch(reason);
}

export function resetKillSwitch(): SafetyStatus {
  return controller.resetKillSwitch();
}

export function assertActive(): void {
  controller.assertActive();
}

export function recordProgrammaticCursor(x: number, y: number): void {
  controller.recordProgrammaticCursor(x, y);
}

export function checkUserMouseHijack(): boolean {
  const pt = screen.getCursorScreenPoint();
  return controller.checkUserMouseHijack(pt);
}
