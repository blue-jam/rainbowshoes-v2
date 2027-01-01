import type { NextRequest } from "next/server";

import {
  checkAdminOrigin,
  extractRawPathname,
  misconfiguredServiceUnavailableResponse,
  problemJsonResponse,
  sanitizeAdminProxyPath,
  unauthorizedBasicResponse,
  validateAdminBasicEnv,
  verifyBasicAuthHeader,
} from "../../../../src/admin/auth";

export const dynamic = "force-dynamic";

type RouteContext = {
  params: Promise<{ path?: string[] }>;
};

function apiInternalBaseUrl(): string {
  const raw = process.env.API_INTERNAL_URL;
  const base = raw && raw.length > 0 ? raw : "http://127.0.0.1:8080";
  return base.replace(/\/+$/, "");
}

async function handleProxy(request: NextRequest, context: RouteContext): Promise<Response> {
  const pathname = request.nextUrl.pathname;

  // 1. 503 fail-closed on invalid Basic auth env
  const config = validateAdminBasicEnv(process.env);
  if (!config.ok) {
    return misconfiguredServiceUnavailableResponse(pathname);
  }

  // 2. 401 Basic auth check (defense-in-depth alongside proxy.ts)
  const authHeader = request.headers.get("authorization");
  const authorized = await verifyBasicAuthHeader(authHeader, config.user, config.password);
  if (!authorized) {
    console.warn(
      JSON.stringify({
        level: "warn",
        event: "admin_api_proxy_auth_failed",
        method: request.method,
        path: pathname,
        reason: authHeader ? "invalid_credentials" : "missing_authorization_header",
      }),
    );
    return unauthorizedBasicResponse(pathname);
  }

  // 3. 403 Origin check on mutating methods
  const originCheck = checkAdminOrigin(
    request.method,
    request.headers.get("origin"),
    request.nextUrl.origin,
    process.env.ADMIN_ALLOWED_ORIGIN,
  );
  if (!originCheck.ok) {
    return problemJsonResponse(403, originCheck.detail, pathname);
  }

  // 4. 400 path traversal rejection
  const { path } = await context.params;
  const sanitized = sanitizeAdminProxyPath(path, extractRawPathname(request.url));
  if (!sanitized.ok) {
    return problemJsonResponse(400, sanitized.detail, pathname);
  }

  // 5. 1:1 proxy to ${API_INTERNAL_URL}/api/v1/admin/{path} preserving query string
  const upstreamUrl = `${apiInternalBaseUrl()}${sanitized.upstreamPath}${request.nextUrl.search}`;
  const forwardHeaders = new Headers();
  if (authHeader) {
    forwardHeaders.set("Authorization", authHeader);
  }
  const contentType = request.headers.get("content-type");
  if (contentType) {
    forwardHeaders.set("Content-Type", contentType);
  }
  const accept = request.headers.get("accept");
  if (accept) {
    forwardHeaders.set("Accept", accept);
  }

  const hasBody = request.method === "POST" || request.method === "PUT";
  let body: ArrayBuffer | undefined;
  if (hasBody) {
    try {
      body = await request.arrayBuffer();
    } catch {
      return problemJsonResponse(400, "Failed to read request body", pathname);
    }
  }

  let upstreamResponse: Response;
  let responseBody: ArrayBuffer | null;
  try {
    upstreamResponse = await fetch(upstreamUrl, {
      method: request.method,
      headers: forwardHeaders,
      body,
      cache: "no-store",
      redirect: "manual",
    });
    responseBody = upstreamResponse.status === 204 ? null : await upstreamResponse.arrayBuffer();
  } catch {
    return problemJsonResponse(500, "Failed to read the internal admin API response", pathname);
  }

  const responseHeaders = new Headers();
  const upstreamContentType = upstreamResponse.headers.get("content-type");
  if (upstreamContentType) {
    responseHeaders.set("Content-Type", upstreamContentType);
  }
  const wwwAuth = upstreamResponse.headers.get("www-authenticate");
  if (wwwAuth) {
    responseHeaders.set("WWW-Authenticate", wwwAuth);
  }
  const allow = upstreamResponse.headers.get("allow");
  if (allow) {
    responseHeaders.set("Allow", allow);
  }
  responseHeaders.set("Cache-Control", "no-store");

  return new Response(responseBody, {
    status: upstreamResponse.status,
    headers: responseHeaders,
  });
}

export async function GET(request: NextRequest, context: RouteContext) {
  return handleProxy(request, context);
}

export async function POST(request: NextRequest, context: RouteContext) {
  return handleProxy(request, context);
}

export async function PUT(request: NextRequest, context: RouteContext) {
  return handleProxy(request, context);
}

export async function DELETE(request: NextRequest, context: RouteContext) {
  return handleProxy(request, context);
}

export { handleProxy as HEAD, handleProxy as OPTIONS, handleProxy as PATCH };
