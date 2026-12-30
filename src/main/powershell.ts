import { execFile } from "node:child_process";

export interface PowerShellResult {
  stdout: string;
  stderr: string;
  exitCode: number;
}

export function encodePowerShellCommand(script: string): string {
  const utf8Header =
    "$ProgressPreference = 'SilentlyContinue';\n" +
    "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8;\n" +
    "$OutputEncoding = [System.Text.Encoding]::UTF8;\n";
  const fullScript = utf8Header + script;
  return Buffer.from(fullScript, "utf16le").toString("base64");
}

export function runPowerShell(
  script: string,
  timeoutMs = 8000
): Promise<PowerShellResult> {
  const encoded = encodePowerShellCommand(script);
  return new Promise((resolve) => {
    execFile(
      "powershell.exe",
      ["-NoProfile", "-NonInteractive", "-EncodedCommand", encoded],
      {
        timeout: timeoutMs,
        maxBuffer: 2 * 1024 * 1024,
        windowsHide: true,
        encoding: "utf8"
      },
      (error, stdout, stderr) => {
        if (error) {
          const exitCode =
            typeof (error as { code?: unknown }).code === "number"
              ? (error as { code: number }).code
              : 1;
          resolve({
            stdout: (stdout ?? "").toString(),
            stderr: (stderr ?? error.message ?? "").toString(),
            exitCode
          });
          return;
        }
        resolve({
          stdout: (stdout ?? "").toString(),
          stderr: (stderr ?? "").toString(),
          exitCode: 0
        });
      }
    );
  });
}

export function psQuote(value: string): string {
  return `'${value.replace(/'/g, "''")}'`;
}
