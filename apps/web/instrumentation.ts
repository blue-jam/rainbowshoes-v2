import { assertValidAdminBasicEnv } from "./src/admin/auth";

export function register() {
  if (process.env.NEXT_PHASE === "phase-production-build") {
    return;
  }
  if (process.env.NEXT_RUNTIME === "edge") {
    return;
  }
  assertValidAdminBasicEnv(process.env);
}
