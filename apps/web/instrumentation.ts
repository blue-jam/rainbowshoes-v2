export async function register() {
  if (process.env.NEXT_PHASE === "phase-production-build") {
    return;
  }
  if (process.env.NEXT_RUNTIME === "nodejs") {
    const { enforceAdminBasicStartup } = await import("./src/admin/startup");
    enforceAdminBasicStartup();
  }
}
