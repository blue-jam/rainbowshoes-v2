import http from "node:http";

const PORT = Number(process.env.MOCK_API_PORT ?? "3101");
const EXPECTED_USER = process.env.ADMIN_BASIC_USER ?? "reviewer";
const EXPECTED_PASS = process.env.ADMIN_BASIC_PASSWORD ?? "test-admin-password-2027!";
const EXPECTED_AUTH = `Basic ${Buffer.from(`${EXPECTED_USER}:${EXPECTED_PASS}`, "utf8").toString("base64")}`;

const WORK_ID = "01937c00-0000-7000-8000-000000000001";
const PRODUCT_PENDING_ID = "01937c00-0000-7000-8000-000000000010";
const PRODUCT_COMPLETED_ID = "01937c00-0000-7000-8000-000000000011";
const CHAR_AUTO_ID = "01937c00-0000-7000-8000-000000000100";
const CHAR_EXTRA_ID = "01937c00-0000-7000-8000-000000000101";

function createInitialState() {
  return {
    workBucket: "few_shot",
    workBucketSource: "auto",
    products: new Map([
      [
        PRODUCT_PENDING_ID,
        {
          product_id: PRODUCT_PENDING_ID,
          name: "😀星乃咲良 アクリルスタンド",
          detail_text: "人気キャラクター星乃咲良の新作グッズです。",
          work_id: WORK_ID,
          work_name: "レインボーテスト作品",
          review_status: "pending",
          completed_at: null,
          completed_by: null,
          candidates: [
            {
              subject: CHAR_AUTO_ID,
              subject_type: "character",
              name: "星乃咲良",
              term: "星乃咲良",
              kind: "full_name",
              field: "product_name",
              judgement: null,
              judged_at: null,
              added_manually: false,
            },
          ],
          highlights: [
            { field: "product_name", start: 2, end: 6, term: "星乃咲良" },
            { field: "detail", start: 8, end: 12, term: "星乃咲良" },
          ],
        },
      ],
      [
        PRODUCT_COMPLETED_ID,
        {
          product_id: PRODUCT_COMPLETED_ID,
          name: "完了済みバッジ",
          detail_text: null,
          work_id: WORK_ID,
          work_name: "レインボーテスト作品",
          review_status: "completed",
          completed_at: "2027-01-01T00:00:00.000000Z",
          completed_by: EXPECTED_USER,
          candidates: [],
          highlights: [],
        },
      ],
    ]),
    characters: [
      {
        character_id: CHAR_AUTO_ID,
        name: "星乃咲良",
        works: [{ work_id: WORK_ID, work_name: "レインボーテスト作品" }],
        aliases: ["さくら"],
      },
      {
        character_id: CHAR_EXTRA_ID,
        name: "天宮ひかり",
        works: [{ work_id: WORK_ID, work_name: "レインボーテスト作品" }],
        aliases: ["ひかり"],
      },
    ],
  };
}

let state = createInitialState();

function sendJson(res, status, data, contentType = "application/json") {
  res.writeHead(status, { "Content-Type": contentType });
  res.end(JSON.stringify(data));
}

function sendProblem(res, status, detail, instance, extraHeaders = {}) {
  res.writeHead(status, {
    "Content-Type": "application/problem+json",
    ...extraHeaders,
  });
  res.end(
    JSON.stringify({
      type: "about:blank",
      title: String(status),
      status,
      detail,
      instance,
    }),
  );
}

async function readBody(req) {
  const chunks = [];
  for await (const chunk of req) {
    chunks.push(chunk);
  }
  return Buffer.concat(chunks).toString("utf8");
}

const server = http.createServer(async (req, res) => {
  const url = new URL(req.url ?? "/", `http://127.0.0.1:${PORT}`);
  const pathname = url.pathname;

  if (pathname === "/__health") {
    res.writeHead(200);
    res.end("ok");
    return;
  }

  if (pathname === "/__reset" && req.method === "POST") {
    state = createInitialState();
    res.writeHead(204);
    res.end();
    return;
  }

  if (req.headers.authorization !== EXPECTED_AUTH) {
    sendProblem(res, 401, "Valid Basic authentication credentials are required", pathname, {
      "WWW-Authenticate": 'Basic realm="admin"',
    });
    return;
  }

  if (
    (req.method === "POST" || req.method === "PUT") &&
    !String(req.headers["content-type"] ?? "")
      .toLowerCase()
      .startsWith("application/json")
  ) {
    sendProblem(res, 415, "Content-Type must be application/json", pathname);
    return;
  }

  if (req.method === "GET" && pathname === "/api/v1/admin/products") {
    const statusFilter = url.searchParams.get("status");
    const items = [...state.products.values()]
      .filter((p) => !statusFilter || p.review_status === statusFilter)
      .map((p) => ({
        product_id: p.product_id,
        name: p.name,
        work_id: p.work_id,
        work_name: p.work_name,
        review_status: p.review_status,
        candidate_count: p.candidates.length,
        unjudged_count: p.candidates.filter((c) => c.judgement === null).length,
        completed_at: p.completed_at,
        completed_by: p.completed_by,
      }));
    sendJson(res, 200, { items, next_cursor: null });
    return;
  }

  if (req.method === "GET" && pathname === "/api/v1/admin/evaluation/summary") {
    const all = [...state.products.values()];
    const completed = all.filter((p) => p.review_status === "completed");
    const byBucket = { popular: 0, few_shot: 0, exclude_from_training: 0, no_work: 0 };
    byBucket[state.workBucket] = completed.length;
    sendJson(res, 200, {
      completed_total: completed.length,
      by_bucket: byBucket,
      works: [
        {
          work_id: WORK_ID,
          work_name: "レインボーテスト作品",
          product_count: all.length,
          completed_count: completed.length,
          bucket: state.workBucket,
          bucket_source: state.workBucketSource,
        },
      ],
    });
    return;
  }

  if (req.method === "GET" && pathname === "/api/v1/admin/characters") {
    const q = (url.searchParams.get("query") ?? "").trim().toLowerCase();
    const items = state.characters.filter(
      (c) =>
        !q ||
        c.name.toLowerCase().includes(q) ||
        c.aliases.some((a) => a.toLowerCase().includes(q)),
    );
    sendJson(res, 200, { items, next_cursor: null });
    return;
  }

  const bucketMatch = pathname.match(/^\/api\/v1\/admin\/evaluation\/buckets\/([^/]+)$/);
  if (bucketMatch) {
    if (bucketMatch[1] !== WORK_ID) {
      sendProblem(res, 404, "Work not found", pathname);
      return;
    }
    if (req.method === "PUT") {
      const body = JSON.parse(await readBody(req));
      state.workBucket = body.bucket;
      state.workBucketSource = "manual";
      res.writeHead(204);
      res.end();
      return;
    }
    if (req.method === "DELETE") {
      state.workBucket = "few_shot";
      state.workBucketSource = "auto";
      res.writeHead(204);
      res.end();
      return;
    }
  }

  const productMatch = pathname.match(/^\/api\/v1\/admin\/products\/([^/]+)$/);
  if (productMatch && req.method === "GET") {
    const product = state.products.get(productMatch[1]);
    if (!product) {
      sendProblem(res, 404, "Product not found", pathname);
      return;
    }
    sendJson(res, 200, product);
    return;
  }

  const judgeMatch = pathname.match(
    /^\/api\/v1\/admin\/products\/([^/]+)\/candidates\/([^/]+)\/(approve|reject)$/,
  );
  if (judgeMatch && req.method === "POST") {
    const [, productId, subject, action] = judgeMatch;
    const product = state.products.get(productId);
    if (!product) {
      sendProblem(res, 404, "Product not found", pathname);
      return;
    }
    if (product.review_status === "completed") {
      sendProblem(res, 409, "Completed product reviews cannot be modified", pathname);
      return;
    }
    const cand = product.candidates.find((c) => c.subject === subject);
    if (!cand) {
      sendProblem(res, 404, "Candidate not found", pathname);
      return;
    }
    if (cand.added_manually && action === "reject") {
      sendProblem(res, 409, "Manually added characters cannot be rejected", pathname);
      return;
    }
    cand.judgement = action === "approve" ? "approved" : "rejected";
    cand.judged_at = new Date().toISOString();
    res.writeHead(204);
    res.end();
    return;
  }

  const addCharMatch = pathname.match(/^\/api\/v1\/admin\/products\/([^/]+)\/characters$/);
  if (addCharMatch && req.method === "POST") {
    const product = state.products.get(addCharMatch[1]);
    if (!product) {
      sendProblem(res, 404, "Product not found", pathname);
      return;
    }
    const body = JSON.parse(await readBody(req));
    const ch = state.characters.find((c) => c.character_id === body.character_id);
    if (!ch) {
      sendProblem(res, 404, "Character not found", pathname);
      return;
    }
    if (product.candidates.some((c) => c.subject === ch.character_id)) {
      sendProblem(res, 409, "Character already exists", pathname);
      return;
    }
    const row = {
      subject: ch.character_id,
      subject_type: "character",
      name: ch.name,
      term: ch.name,
      kind: "full_name",
      field: "detail",
      judgement: "approved",
      judged_at: new Date().toISOString(),
      added_manually: true,
    };
    product.candidates.push(row);
    sendJson(res, 201, row);
    return;
  }

  const delCharMatch = pathname.match(/^\/api\/v1\/admin\/products\/([^/]+)\/characters\/([^/]+)$/);
  if (delCharMatch && req.method === "DELETE") {
    const [, productId, charId] = delCharMatch;
    const product = state.products.get(productId);
    if (!product) {
      sendProblem(res, 404, "Product not found", pathname);
      return;
    }
    const idx = product.candidates.findIndex((c) => c.subject === charId);
    if (idx === -1) {
      sendProblem(res, 404, "Candidate not found", pathname);
      return;
    }
    if (!product.candidates[idx].added_manually) {
      sendProblem(res, 409, "Only manually added characters can be deleted", pathname);
      return;
    }
    product.candidates.splice(idx, 1);
    res.writeHead(204);
    res.end();
    return;
  }

  const completeMatch = pathname.match(/^\/api\/v1\/admin\/products\/([^/]+)\/complete$/);
  if (completeMatch && req.method === "POST") {
    const product = state.products.get(completeMatch[1]);
    if (!product) {
      sendProblem(res, 404, "Product not found", pathname);
      return;
    }
    if (product.review_status === "completed") {
      res.writeHead(204);
      res.end();
      return;
    }
    if (product.candidates.some((c) => c.judgement === null)) {
      sendProblem(
        res,
        409,
        "All character and group candidates must be judged before completing review",
        pathname,
      );
      return;
    }
    product.review_status = "completed";
    product.completed_at = new Date().toISOString();
    product.completed_by = EXPECTED_USER;
    res.writeHead(204);
    res.end();
    return;
  }

  sendProblem(res, 404, "Not found", pathname);
});

server.listen(PORT, "127.0.0.1", () => {
  console.log(`Mock admin API listening on http://127.0.0.1:${PORT}`);
});
