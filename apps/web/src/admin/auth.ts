export const MIN_ADMIN_BASIC_PASSWORD_CHARS = 20;

export type AdminBasicConfigResult =
  { ok: true; user: string; password: string } | { ok: false; reason: string };

const STATUS_TITLES: Record<number, string> = {
  400: "Bad Request",
  401: "Unauthorized",
  403: "Forbidden",
  404: "Not Found",
  405: "Method Not Allowed",
  409: "Conflict",
  415: "Unsupported Media Type",
  500: "Internal Server Error",
  502: "Bad Gateway",
  503: "Service Unavailable",
};

/**
 * Validates `ADMIN_BASIC_USER` and `ADMIN_BASIC_PASSWORD`.
 * - User: required, non-empty, must not contain `:` (RFC 7617).
 * - Password: required, non-empty, at least 20 Unicode scalar values (`[...password].length >= 20`).
 */
export function validateAdminBasicEnv(
  env: Record<string, string | undefined>,
): AdminBasicConfigResult {
  const user = env.ADMIN_BASIC_USER;
  if (!user) {
    return { ok: false, reason: "ADMIN_BASIC_USER is required" };
  }
  if (user.includes(":")) {
    return { ok: false, reason: "ADMIN_BASIC_USER must not contain ':'" };
  }
  const password = env.ADMIN_BASIC_PASSWORD;
  if (!password) {
    return { ok: false, reason: "ADMIN_BASIC_PASSWORD is required" };
  }
  if ([...password].length < MIN_ADMIN_BASIC_PASSWORD_CHARS) {
    return {
      ok: false,
      reason: `ADMIN_BASIC_PASSWORD must be at least ${MIN_ADMIN_BASIC_PASSWORD_CHARS} Unicode characters`,
    };
  }
  return { ok: true, user, password };
}

/**
 * Throws an error to halt server startup when Basic authentication env vars are invalid.
 */
export function assertValidAdminBasicEnv(env: Record<string, string | undefined>): {
  user: string;
  password: string;
} {
  const result = validateAdminBasicEnv(env);
  if (!result.ok) {
    throw new Error(`Invalid admin Basic auth configuration: ${result.reason}`);
  }
  return { user: result.user, password: result.password };
}

/**
 * Constant-time string comparison using fixed 32-byte SHA-256 digests so length mismatches never
 * throw `RangeError` and both Edge and Node runtimes are supported.
 */
export async function constantTimeEqual(a: string, b: string): Promise<boolean> {
  const encoder = new TextEncoder();
  const [hashA, hashB] = await Promise.all([
    crypto.subtle.digest("SHA-256", encoder.encode(a)),
    crypto.subtle.digest("SHA-256", encoder.encode(b)),
  ]);
  const bytesA = new Uint8Array(hashA);
  const bytesB = new Uint8Array(hashB);
  let diff = 0;
  for (let i = 0; i < bytesA.length; i += 1) {
    diff |= bytesA[i] ^ bytesB[i];
  }
  return diff === 0;
}

const STRICT_BASE64_RE = /^[A-Za-z0-9+/]*={0,2}$/;

function decodeStrictBase64Utf8(token: string): string | null {
  if (token.length === 0 || token.length % 4 !== 0 || !STRICT_BASE64_RE.test(token)) {
    return null;
  }
  try {
    const binary = atob(token);
    if (btoa(binary) !== token) {
      return null;
    }
    const bytes = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; i += 1) {
      bytes[i] = binary.charCodeAt(i);
    }
    return new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes);
  } catch {
    return null;
  }
}

/**
 * Verifies an HTTP `Authorization` header against expected Basic credentials.
 * - ASCII case-insensitive `Basic` scheme (RFC 9110/7617)
 * - Strict Base64 UTF-8 decode
 * - Split on first `:` only (passwords containing `:` are allowed)
 * - Constant-time comparison of both username and password without short-circuiting
 */
export async function verifyBasicAuthHeader(
  authorizationHeader: string | null,
  expectedUser: string,
  expectedPassword: string,
): Promise<boolean> {
  if (!authorizationHeader) {
    return false;
  }
  const spaceIdx = authorizationHeader.indexOf(" ");
  if (spaceIdx <= 0) {
    return false;
  }
  const scheme = authorizationHeader.slice(0, spaceIdx);
  if (scheme.length !== 5 || !/^[Bb][Aa][Ss][Ii][Cc]$/.test(scheme)) {
    return false;
  }
  let tokenStart = spaceIdx + 1;
  while (tokenStart < authorizationHeader.length && authorizationHeader[tokenStart] === " ") {
    tokenStart += 1;
  }
  const token = authorizationHeader.slice(tokenStart);
  if (token.length === 0 || /\s/.test(token)) {
    return false;
  }
  const decoded = decodeStrictBase64Utf8(token);
  if (decoded === null) {
    return false;
  }
  const colonIdx = decoded.indexOf(":");
  if (colonIdx === -1) {
    return false;
  }
  const actualUser = decoded.slice(0, colonIdx);
  const actualPassword = decoded.slice(colonIdx + 1);
  const [userMatch, passwordMatch] = await Promise.all([
    constantTimeEqual(actualUser, expectedUser),
    constantTimeEqual(actualPassword, expectedPassword),
  ]);
  return userMatch && passwordMatch;
}

/**
 * Builds an RFC 9457 `application/problem+json` response.
 */
export function problemJsonResponse(
  status: number,
  detail: string,
  instance: string,
  extraHeaders?: Record<string, string>,
): Response {
  const headers = new Headers(extraHeaders);
  headers.set("Content-Type", "application/problem+json");
  return new Response(
    JSON.stringify({
      type: "about:blank",
      title: STATUS_TITLES[status] ?? "Error",
      status,
      detail,
      instance,
    }),
    { status, headers },
  );
}

export function unauthorizedBasicResponse(pathname: string): Response {
  return problemJsonResponse(401, "Valid Basic authentication credentials are required", pathname, {
    "WWW-Authenticate": 'Basic realm="admin"',
  });
}

export function misconfiguredServiceUnavailableResponse(pathname: string): Response {
  return problemJsonResponse(503, "Admin authentication is not properly configured", pathname);
}

/**
 * Checks `Origin` header for mutating requests (`POST`, `PUT`, `DELETE`) on `/admin/api/**`.
 */
export function checkAdminOrigin(
  method: string,
  originHeader: string | null,
  requestOrigin: string,
  allowedOriginEnv: string | undefined,
): { ok: true } | { ok: false; detail: string } {
  const upper = method.toUpperCase();
  if (upper !== "POST" && upper !== "PUT" && upper !== "DELETE") {
    return { ok: true };
  }
  if (!originHeader) {
    return { ok: false, detail: "Origin header is required for state-changing requests" };
  }
  const expectedOrigin =
    allowedOriginEnv && allowedOriginEnv.length > 0 ? allowedOriginEnv : requestOrigin;
  if (originHeader !== expectedOrigin) {
    return { ok: false, detail: "Origin does not match allowed admin origin" };
  }
  return { ok: true };
}

/**
 * Extracts the raw request pathname from a URL string without running WHATWG `new URL()` dot-segment
 * normalization (which collapses `%2e%2e` / `..` segments before inspection).
 */
export function extractRawPathname(rawUrl: string): string {
  const withoutFragment = rawUrl.split("#", 1)[0] ?? rawUrl;
  const withoutQuery = withoutFragment.split("?", 1)[0] ?? withoutFragment;
  const schemeIdx = withoutQuery.indexOf("://");
  if (schemeIdx !== -1) {
    const slashIdx = withoutQuery.indexOf("/", schemeIdx + 3);
    return slashIdx === -1 ? "/" : withoutQuery.slice(slashIdx);
  }
  return withoutQuery;
}

/**
 * Validates and builds the upstream `/api/v1/admin/...` path from `/admin/api/[...path]` segments,
 * rejecting dot segments and path traversal encodings with 400.
 */
export function sanitizeAdminProxyPath(
  segments: string[] | undefined,
  rawPathname: string,
): { ok: true; upstreamPath: string } | { ok: false; detail: string } {
  if (!segments || segments.length === 0) {
    return { ok: false, detail: "Missing admin API path" };
  }
  const prefix = "/admin/api/";
  if (!rawPathname.startsWith(prefix)) {
    return { ok: false, detail: "Invalid admin API path prefix" };
  }
  const rawTail = rawPathname.slice(prefix.length);
  if (
    rawTail.length === 0 ||
    rawTail.includes("\\") ||
    /(?:^|\/)\.{1,2}(?:\/|$)/.test(rawTail) ||
    /%2e/i.test(rawTail) ||
    /%2f/i.test(rawTail) ||
    /%5c/i.test(rawTail) ||
    /%00/i.test(rawTail)
  ) {
    return { ok: false, detail: "Path traversal or encoded separator is not allowed" };
  }
  const encodedSegments: string[] = [];
  for (const seg of segments) {
    if (
      seg.length === 0 ||
      seg === "." ||
      seg === ".." ||
      seg.includes("/") ||
      seg.includes("\\") ||
      seg.includes("\0")
    ) {
      return { ok: false, detail: "Invalid path segment" };
    }
    encodedSegments.push(encodeURIComponent(seg));
  }
  return { ok: true, upstreamPath: `/api/v1/admin/${encodedSegments.join("/")}` };
}
