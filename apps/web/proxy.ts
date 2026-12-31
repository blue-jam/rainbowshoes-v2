import type { NextRequest } from "next/server";
import { NextResponse } from "next/server";

import {
  misconfiguredServiceUnavailableResponse,
  unauthorizedBasicResponse,
  validateAdminBasicEnv,
  verifyBasicAuthHeader,
} from "./src/admin/auth";

export async function proxy(request: NextRequest) {
  const pathname = request.nextUrl.pathname;
  const config = validateAdminBasicEnv(process.env);
  if (!config.ok) {
    console.error(
      JSON.stringify({
        level: "error",
        event: "admin_basic_auth_misconfigured",
        path: pathname,
      }),
    );
    return misconfiguredServiceUnavailableResponse(pathname);
  }

  const authHeader = request.headers.get("authorization");
  const authorized = await verifyBasicAuthHeader(authHeader, config.user, config.password);
  if (!authorized) {
    console.warn(
      JSON.stringify({
        level: "warn",
        event: "admin_basic_auth_failed",
        method: request.method,
        path: pathname,
        reason: authHeader ? "invalid_credentials" : "missing_authorization_header",
      }),
    );
    return unauthorizedBasicResponse(pathname);
  }

  return NextResponse.next();
}

export const config = {
  matcher: ["/admin", "/admin/:path*"],
};
