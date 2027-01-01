import type { NextRequest } from "next/server";
import { NextResponse } from "next/server";

import {
  checkAdminOrigin,
  extractRawPathname,
  misconfiguredServiceUnavailableResponse,
  problemJsonResponse,
  sanitizeAdminProxyPath,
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

  if (pathname === "/admin/api" || pathname.startsWith("/admin/api/")) {
    const originCheck = checkAdminOrigin(
      request.method,
      request.headers.get("origin"),
      request.nextUrl.origin,
      process.env.ADMIN_ALLOWED_ORIGIN,
    );
    if (!originCheck.ok) {
      return problemJsonResponse(403, originCheck.detail, pathname);
    }

    const rawPath = extractRawPathname(request.url);
    const rawSegments = rawPath.startsWith("/admin/api/")
      ? rawPath.slice("/admin/api/".length).split("/")
      : [];
    const sanitized = sanitizeAdminProxyPath(rawSegments, rawPath);
    if (!sanitized.ok) {
      return problemJsonResponse(400, sanitized.detail, pathname);
    }
  }

  return NextResponse.next();
}

export const config = {
  matcher: ["/admin", "/admin/:path*"],
};
