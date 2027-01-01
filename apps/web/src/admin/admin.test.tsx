import { NextRequest } from "next/server";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";

import { GET, POST } from "../../app/admin/api/[...path]/route";
import { proxy } from "../../proxy";
import {
  assertValidAdminBasicEnv,
  checkAdminOrigin,
  constantTimeEqual,
  sanitizeAdminProxyPath,
  validateAdminBasicEnv,
  verifyBasicAuthHeader,
} from "./auth";
import { HighlightedText } from "./HighlightedText";
import { splitTextByHighlights } from "./highlights";

const TEST_USER = "reviewer";
const TEST_PASS = "test:admin-password-2027!";

function basicHeader(user: string, pass: string): string {
  return `Basic ${Buffer.from(`${user}:${pass}`, "utf8").toString("base64")}`;
}

describe("validateAdminBasicEnv & assertValidAdminBasicEnv", () => {
  it("rejects missing, empty, or colon-containing username", () => {
    expect(validateAdminBasicEnv({ ADMIN_BASIC_PASSWORD: TEST_PASS }).ok).toBe(false);
    expect(
      validateAdminBasicEnv({ ADMIN_BASIC_USER: "", ADMIN_BASIC_PASSWORD: TEST_PASS }).ok,
    ).toBe(false);
    expect(
      validateAdminBasicEnv({ ADMIN_BASIC_USER: "bad:user", ADMIN_BASIC_PASSWORD: TEST_PASS }).ok,
    ).toBe(false);
  });

  it("enforces at least 20 Unicode scalar values (counting surrogate pairs as 1)", () => {
    expect(validateAdminBasicEnv({ ADMIN_BASIC_USER: TEST_USER }).ok).toBe(false);
    expect(
      validateAdminBasicEnv({ ADMIN_BASIC_USER: TEST_USER, ADMIN_BASIC_PASSWORD: "" }).ok,
    ).toBe(false);
    expect(
      validateAdminBasicEnv({
        ADMIN_BASIC_USER: TEST_USER,
        ADMIN_BASIC_PASSWORD: "1234567890123456789",
      }).ok,
    ).toBe(false);

    // 19 emoji = 38 UTF-16 code units, but only 19 Unicode scalar values -> MUST FAIL!
    const nineteenEmoji = "😀".repeat(19);
    expect(nineteenEmoji.length).toBe(38);
    expect(
      validateAdminBasicEnv({
        ADMIN_BASIC_USER: TEST_USER,
        ADMIN_BASIC_PASSWORD: nineteenEmoji,
      }).ok,
    ).toBe(false);
    expect(() =>
      assertValidAdminBasicEnv({
        ADMIN_BASIC_USER: TEST_USER,
        ADMIN_BASIC_PASSWORD: nineteenEmoji,
      }),
    ).toThrow();

    // 20 emoji -> PASS!
    const twentyEmoji = "😀".repeat(20);
    expect(
      validateAdminBasicEnv({
        ADMIN_BASIC_USER: TEST_USER,
        ADMIN_BASIC_PASSWORD: twentyEmoji,
      }).ok,
    ).toBe(true);
    // Password containing colons -> PASS!
    expect(
      validateAdminBasicEnv({
        ADMIN_BASIC_USER: TEST_USER,
        ADMIN_BASIC_PASSWORD: TEST_PASS,
      }).ok,
    ).toBe(true);
  });
});

describe("constantTimeEqual & verifyBasicAuthHeader", () => {
  it("preserves a leading Unicode character in the configured username", async () => {
    const user = "\uFEFFreviewer";
    await expect(
      verifyBasicAuthHeader(basicHeader(user, TEST_PASS), user, TEST_PASS),
    ).resolves.toBe(true);
  });

  it("compares strings of differing lengths without throwing RangeError", async () => {
    await expect(constantTimeEqual("short", "a-much-longer-secret-string")).resolves.toBe(false);
    await expect(constantTimeEqual("", "non-empty")).resolves.toBe(false);
    await expect(constantTimeEqual(TEST_PASS, TEST_PASS)).resolves.toBe(true);
  });

  it("handles ASCII case-insensitive Basic scheme, colons in password, and rejects malformed headers", async () => {
    const encoded = Buffer.from(`${TEST_USER}:${TEST_PASS}`, "utf8").toString("base64");
    expect(await verifyBasicAuthHeader(`Basic ${encoded}`, TEST_USER, TEST_PASS)).toBe(true);
    expect(await verifyBasicAuthHeader(`bAsIc ${encoded}`, TEST_USER, TEST_PASS)).toBe(true);
    expect(await verifyBasicAuthHeader(`Bearer ${encoded}`, TEST_USER, TEST_PASS)).toBe(false);
    expect(await verifyBasicAuthHeader("Basic not-valid-base64!!!", TEST_USER, TEST_PASS)).toBe(
      false,
    );
    expect(
      await verifyBasicAuthHeader(
        `Basic ${Buffer.from("no-colon", "utf8").toString("base64")}`,
        TEST_USER,
        TEST_PASS,
      ),
    ).toBe(false);
    expect(
      await verifyBasicAuthHeader(
        basicHeader(TEST_USER, "wrong-password-1234567890"),
        TEST_USER,
        TEST_PASS,
      ),
    ).toBe(false);
    expect(await verifyBasicAuthHeader(null, TEST_USER, TEST_PASS)).toBe(false);
  });
});

describe("checkAdminOrigin & sanitizeAdminProxyPath", () => {
  it("enforces strict Origin match on mutating requests", () => {
    expect(
      checkAdminOrigin("GET", null, "http://127.0.0.1:3100", "https://rainbowshoes.moe").ok,
    ).toBe(true);
    expect(
      checkAdminOrigin("POST", null, "http://127.0.0.1:3100", "https://rainbowshoes.moe").ok,
    ).toBe(false);
    expect(
      checkAdminOrigin(
        "POST",
        "https://evil.example",
        "http://127.0.0.1:3100",
        "https://rainbowshoes.moe",
      ).ok,
    ).toBe(false);
    expect(
      checkAdminOrigin(
        "PUT",
        "https://rainbowshoes.moe",
        "http://127.0.0.1:3100",
        "https://rainbowshoes.moe",
      ).ok,
    ).toBe(true);
    expect(
      checkAdminOrigin("DELETE", "http://127.0.0.1:3100", "http://127.0.0.1:3100", undefined).ok,
    ).toBe(true);
  });

  it("rejects path traversal and encoded separators", () => {
    expect(sanitizeAdminProxyPath(["products"], "/admin/api/products")).toEqual({
      ok: true,
      upstreamPath: "/api/v1/admin/products",
    });
    expect(sanitizeAdminProxyPath(["..", "healthz"], "/admin/api/../healthz").ok).toBe(false);
    expect(sanitizeAdminProxyPath(["products", "."], "/admin/api/products/.").ok).toBe(false);
    expect(sanitizeAdminProxyPath(["products"], "/admin/api/products/%2e%2e/secret").ok).toBe(
      false,
    );
    expect(sanitizeAdminProxyPath(["products"], "/admin/api/products/a%2fb").ok).toBe(false);
  });
});

describe("proxy middleware & /admin/api route handler precedence", () => {
  const originalEnv = { ...process.env };

  afterEach(() => {
    process.env = { ...originalEnv };
    vi.restoreAllMocks();
  });

  it("fails closed with 503 Problem Details when env is invalid (never 401)", async () => {
    delete process.env.ADMIN_BASIC_USER;
    delete process.env.ADMIN_BASIC_PASSWORD;

    const req = new NextRequest("http://127.0.0.1:3100/admin");
    const res = await proxy(req);
    expect(res.status).toBe(503);
    expect(res.headers.get("content-type")).toBe("application/problem+json");
    expect(res.headers.get("www-authenticate")).toBeNull();
    const body = await res.json();
    expect(body.status).toBe(503);
  });

  it("returns 401 with WWW-Authenticate and Problem Details when unauthenticated", async () => {
    process.env.ADMIN_BASIC_USER = TEST_USER;
    process.env.ADMIN_BASIC_PASSWORD = TEST_PASS;

    const req = new NextRequest("http://127.0.0.1:3100/admin");
    const res = await proxy(req);
    expect(res.status).toBe(401);
    expect(res.headers.get("content-type")).toBe("application/problem+json");
    expect(res.headers.get("www-authenticate")).toBe('Basic realm="admin"');
  });

  it("returns Problem Details when reading the internal response fails", async () => {
    process.env.ADMIN_BASIC_USER = TEST_USER;
    process.env.ADMIN_BASIC_PASSWORD = TEST_PASS;
    const upstream = new Response();
    vi.spyOn(upstream, "arrayBuffer").mockRejectedValueOnce(new TypeError("response interrupted"));
    vi.spyOn(globalThis, "fetch").mockResolvedValueOnce(upstream);

    const request = new NextRequest("http://127.0.0.1:3100/admin/api/products", {
      headers: { authorization: basicHeader(TEST_USER, TEST_PASS) },
    });
    const response = await GET(request, { params: Promise.resolve({ path: ["products"] }) });
    expect(response.status).toBe(500);
    expect(response.headers.get("content-type")).toBe("application/problem+json");
  });

  it("enforces 503 -> 401 -> 403 -> 400 -> upstream in /admin/api/[...path]", async () => {
    process.env.ADMIN_BASIC_USER = TEST_USER;
    process.env.ADMIN_BASIC_PASSWORD = TEST_PASS;
    process.env.ADMIN_ALLOWED_ORIGIN = "https://rainbowshoes.moe";
    process.env.API_INTERNAL_URL = "http://api.internal:8080";

    // 401 beats 403
    const unauthPost = new NextRequest("http://127.0.0.1:3100/admin/api/products/1/complete", {
      method: "POST",
    });
    const res401 = await POST(unauthPost, {
      params: Promise.resolve({ path: ["products", "1", "complete"] }),
    });
    expect(res401.status).toBe(401);
    expect(res401.headers.get("content-type")).toBe("application/problem+json");

    // 403 on mismatched Origin
    const badOriginPost = new NextRequest("http://127.0.0.1:3100/admin/api/products/1/complete", {
      method: "POST",
      headers: {
        authorization: basicHeader(TEST_USER, TEST_PASS),
        origin: "https://evil.example",
      },
    });
    const res403 = await POST(badOriginPost, {
      params: Promise.resolve({ path: ["products", "1", "complete"] }),
    });
    expect(res403.status).toBe(403);
    expect(res403.headers.get("content-type")).toBe("application/problem+json");

    // 400 on path traversal
    const traversalGet = new NextRequest("http://127.0.0.1:3100/admin/api/products/%2e%2e/secret", {
      method: "GET",
      headers: { authorization: basicHeader(TEST_USER, TEST_PASS) },
    });
    const res400 = await GET(traversalGet, {
      params: Promise.resolve({ path: ["products", "..", "secret"] }),
    });
    expect(res400.status).toBe(400);
    expect(res400.headers.get("content-type")).toBe("application/problem+json");

    // 200 proxies 1:1 with query string and Authorization preserved
    const fetchSpy = vi.spyOn(globalThis, "fetch").mockResolvedValueOnce(
      new Response(JSON.stringify({ items: [], next_cursor: null }), {
        status: 200,
        headers: { "Content-Type": "application/json" },
      }),
    );
    const okGet = new NextRequest(
      "http://127.0.0.1:3100/admin/api/products?status=pending&limit=5",
      {
        method: "GET",
        headers: { authorization: basicHeader(TEST_USER, TEST_PASS) },
      },
    );
    const res200 = await GET(okGet, { params: Promise.resolve({ path: ["products"] }) });
    expect(res200.status).toBe(200);
    expect(fetchSpy).toHaveBeenCalledTimes(1);
    const [calledUrl, calledInit] = fetchSpy.mock.calls[0];
    expect(calledUrl).toBe("http://api.internal:8080/api/v1/admin/products?status=pending&limit=5");
    expect(calledInit).toBeDefined();
    expect(new Headers(calledInit?.headers).get("Authorization")).toBe(
      basicHeader(TEST_USER, TEST_PASS),
    );
  });
});

describe("UTF-16 highlight rendering", () => {
  it("slices Japanese and surrogate-pair emoji text accurately into <mark> tags", () => {
    const text = "😀星乃咲良バッジ✨";
    // 😀 is 2 UTF-16 code units; 星乃咲良 is [2, 6)
    const segments = splitTextByHighlights(text, [
      { field: "product_name", start: 2, end: 6, term: "星乃咲良" },
    ]);
    expect(segments).toEqual([
      { start: 0, text: "😀", highlighted: false, terms: [] },
      { start: 2, text: "星乃咲良", highlighted: true, terms: ["星乃咲良"] },
      { start: 6, text: "バッジ✨", highlighted: false, terms: [] },
    ]);

    const html = renderToStaticMarkup(
      <HighlightedText
        text={text}
        ranges={[{ field: "product_name", start: 2, end: 6, term: "星乃咲良" }]}
      />,
    );
    expect(html).toContain('<mark title="星乃咲良">星乃咲良</mark>');
  });
});
