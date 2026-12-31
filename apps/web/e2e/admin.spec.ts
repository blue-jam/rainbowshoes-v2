import { spawn } from "node:child_process";
import http from "node:http";

import { expect, test } from "@playwright/test";

function rawHttpGet(
  path: string,
  headers: Record<string, string>,
): Promise<{ status: number; contentType: string | undefined }> {
  return new Promise((resolve, reject) => {
    const req = http.request(
      { hostname: "127.0.0.1", port: 3100, method: "GET", path, headers },
      (res) => {
        res.resume();
        res.on("end", () =>
          resolve({
            status: res.statusCode ?? 0,
            contentType: res.headers["content-type"],
          }),
        );
      },
    );
    req.on("error", reject);
    req.end();
  });
}

const ADMIN_USER = "reviewer";
const ADMIN_PASS = "test-admin-password-2027!";
const BASIC_HEADER = `Basic ${Buffer.from(`${ADMIN_USER}:${ADMIN_PASS}`, "utf8").toString("base64")}`;
const WORK_ID = "01937c00-0000-7000-8000-000000000001";
const PRODUCT_PENDING_ID = "01937c00-0000-7000-8000-000000000010";
const CHAR_AUTO_ID = "01937c00-0000-7000-8000-000000000100";

test.describe
  .serial("Admin review UI & proxy E2E", () => {
    test.beforeEach(async ({ request }) => {
      const reset = await request.post("http://127.0.0.1:3101/__reset");
      expect(reset.status()).toBe(204);
    });

    test("unauthenticated access to /admin and /admin/api returns 401 with WWW-Authenticate", async ({
      request,
    }) => {
      const pageRes = await request.get("/admin");
      expect(pageRes.status()).toBe(401);
      expect(pageRes.headers()["www-authenticate"]).toBe('Basic realm="admin"');
      expect(pageRes.headers()["content-type"]).toContain("application/problem+json");

      const apiRes = await request.get("/admin/api/products");
      expect(apiRes.status()).toBe(401);
      expect(apiRes.headers()["www-authenticate"]).toBe('Basic realm="admin"');
    });

    test("mutating /admin/api requests require matching Origin (403) and reject path traversal (400)", async ({
      request,
    }) => {
      const badOrigin = await request.post(`/admin/api/products/${PRODUCT_PENDING_ID}/complete`, {
        headers: {
          Authorization: BASIC_HEADER,
          Origin: "https://evil.example",
          "Content-Type": "application/json",
        },
        data: "{}",
      });
      expect(badOrigin.status()).toBe(403);
      expect(badOrigin.headers()["content-type"]).toContain("application/problem+json");

      const missingOrigin = await request.post(
        `/admin/api/products/${PRODUCT_PENDING_ID}/complete`,
        {
          headers: {
            Authorization: BASIC_HEADER,
            "Content-Type": "application/json",
          },
          data: "{}",
        },
      );
      expect(missingOrigin.status()).toBe(403);

      const traversal = await rawHttpGet("/admin/api/products/..%2fsecret", {
        Authorization: BASIC_HEADER,
      });
      expect(traversal.status).toBe(400);
      expect(traversal.contentType).toContain("application/problem+json");

      const encodedDots = await rawHttpGet("/admin/api/products/%2e%2e%2fsecret", {
        Authorization: BASIC_HEADER,
      });
      expect(encodedDots.status).toBe(400);
      expect(encodedDots.contentType).toContain("application/problem+json");
    });

    test("standalone server fails to start when ADMIN_BASIC_PASSWORD is under 20 chars", async () => {
      const exitCode = await new Promise<number | null>((resolve) => {
        const child = spawn(process.execPath, [".next/standalone/server.js"], {
          env: {
            ...process.env,
            HOSTNAME: "127.0.0.1",
            PORT: "3109",
            ADMIN_BASIC_USER: "reviewer",
            ADMIN_BASIC_PASSWORD: "too-short-password",
          },
          stdio: "ignore",
        });
        const timer = setTimeout(() => {
          child.kill("SIGKILL");
          resolve(0);
        }, 8000);
        child.on("exit", (code) => {
          clearTimeout(timer);
          resolve(code);
        });
      });
      expect(exitCode).not.toBe(0);
    });

    test("dashboard shows summary, supports bucket override/reset and status filtering", async ({
      browser,
    }) => {
      const context = await browser.newContext({
        httpCredentials: { username: ADMIN_USER, password: ADMIN_PASS },
      });
      const page = await context.newPage();
      await page.goto("/admin");

      await expect(page.getByRole("heading", { name: "評価データサマリー" })).toBeVisible();
      await expect(page.getByTestId("completed-total")).toHaveText("1");
      await expect(page.getByTestId("bucket-count-few_shot")).toHaveText("1");

      const row = page.getByTestId(`work-bucket-row-${WORK_ID}`);
      await row.getByRole("combobox").selectOption("popular");
      await row.getByRole("button", { name: "上書き保存" }).click();
      await expect(row.getByText("手動 (manual)")).toBeVisible();
      await expect(page.getByTestId("bucket-count-popular")).toHaveText("1");

      await row.getByRole("button", { name: "自動に戻す" }).click();
      await expect(row.getByText("自動 (auto)")).toBeVisible();
      await expect(page.getByTestId("bucket-count-few_shot")).toHaveText("1");

      await page.getByRole("button", { name: "未確認 (pending)" }).click();
      await expect(page.getByRole("link", { name: /星乃咲良/ })).toBeVisible();
      await expect(page.getByRole("link", { name: "完了済みバッジ" })).toHaveCount(0);

      await context.close();
    });

    test("direct deep-link to /admin/products/:id supports highlights, misclick correction, manual add/delete, error alert, and completion", async ({
      browser,
    }) => {
      const context = await browser.newContext({
        httpCredentials: { username: ADMIN_USER, password: ADMIN_PASS },
      });
      const page = await context.newPage();

      // Direct deep-link access without visiting /admin first
      await page.goto(`/admin/products/${PRODUCT_PENDING_ID}`);

      // UTF-16 highlight verified with leading emoji
      const nameMarks = page.getByTestId("product-name-text").locator("mark");
      await expect(nameMarks).toHaveCount(1);
      await expect(nameMarks.first()).toHaveText("星乃咲良");

      // Attempting completion while candidate is unjudged shows explicit error alert (409)
      await page.getByRole("button", { name: "確認完了にする" }).click();
      await expect(page.getByRole("alert").filter({ hasText: "エラー:" })).toContainText("409");

      // Approve, then misclick-correct to reject, then back to approve
      const candRow = page.getByTestId(`candidate-row-${CHAR_AUTO_ID}`);
      await candRow.getByRole("button", { name: "承認" }).click();
      await expect(candRow).toContainText("承認 (approved)");
      await candRow.getByRole("button", { name: "却下" }).click();
      await expect(candRow).toContainText("却下 (rejected)");
      await candRow.getByRole("button", { name: "承認" }).click();
      await expect(candRow).toContainText("承認 (approved)");

      // Search off-candidate character, add manually, then remove, then re-add
      await page.getByLabel("キャラクター検索").fill("ひかり");
      await page.getByRole("button", { name: "検索" }).click();
      await expect(page.getByText("天宮ひかり")).toBeVisible();
      await page.getByRole("button", { name: "追加", exact: true }).click();
      await expect(page.getByText("手動追加", { exact: true })).toBeVisible();

      await page.getByRole("button", { name: "手動追加を取り消す" }).click();
      await expect(page.getByText("手動追加", { exact: true })).toHaveCount(0);

      // Complete review -> navigates back to /admin
      await page.getByRole("button", { name: "確認完了にする" }).click();
      await expect(page).toHaveURL(/\/admin$/);
      await expect(page.getByTestId("completed-total")).toHaveText("2");

      await context.close();
    });
  });
