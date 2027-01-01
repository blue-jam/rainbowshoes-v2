import { validateAdminBasicEnv } from "./auth";

export function enforceAdminBasicStartup(): void {
  const result = validateAdminBasicEnv(process.env);
  if (!result.ok) {
    console.error(`Invalid admin Basic auth configuration: ${result.reason}`);
    process.exit(1);
  }
}
