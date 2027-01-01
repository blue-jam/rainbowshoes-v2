import type { components } from "../api/schema";

export type AdminProductListResponse = components["schemas"]["AdminProductListResponse"];
export type AdminProductSummary = components["schemas"]["AdminProductSummary"];
export type AdminProductDetailResponse = components["schemas"]["AdminProductDetailResponse"];
export type AdminCandidateItem = components["schemas"]["AdminCandidateItem"];
export type AdminCharacterSearchResponse = components["schemas"]["AdminCharacterSearchResponse"];
export type AdminCharacterItem = components["schemas"]["AdminCharacterItem"];
export type EvaluationSummaryResponse = components["schemas"]["EvaluationSummaryResponse"];
export type EvaluationWorkSummary = components["schemas"]["EvaluationWorkSummary"];
export type EvaluationRecordsResponse = components["schemas"]["EvaluationRecordsResponse"];
export type HighlightRange = components["schemas"]["HighlightRange"];
export type ProblemDetails = components["schemas"]["ProblemDetails"];

export type EvaluationBucketName = "popular" | "few_shot" | "exclude_from_training";

export class AdminApiError extends Error {
  readonly status: number;
  readonly problem?: Partial<ProblemDetails>;

  constructor(status: number, message: string, problem?: Partial<ProblemDetails>) {
    super(message);
    this.name = "AdminApiError";
    this.status = status;
    this.problem = problem;
  }
}

async function parseError(response: Response): Promise<AdminApiError> {
  try {
    const data = (await response.json()) as Partial<ProblemDetails>;
    const detail =
      typeof data.detail === "string" && data.detail.length > 0
        ? data.detail
        : typeof data.title === "string" && data.title.length > 0
          ? data.title
          : `HTTP ${response.status}`;
    return new AdminApiError(response.status, `${detail} (HTTP ${response.status})`, data);
  } catch {
    return new AdminApiError(response.status, `操作に失敗しました (HTTP ${response.status})`);
  }
}

async function requestJson<T>(path: string, init?: RequestInit): Promise<T> {
  const response = await fetch(`/admin/api/${path}`, {
    ...init,
    cache: "no-store",
    credentials: "same-origin",
  });
  if (!response.ok) {
    throw await parseError(response);
  }
  return (await response.json()) as T;
}

async function requestNoContent(path: string, init?: RequestInit): Promise<void> {
  const response = await fetch(`/admin/api/${path}`, {
    ...init,
    cache: "no-store",
    credentials: "same-origin",
  });
  if (!response.ok) {
    throw await parseError(response);
  }
}

export function fetchAdminProducts(params: {
  status?: "pending" | "completed";
  cursor?: string;
  limit?: number;
}): Promise<AdminProductListResponse> {
  const search = new URLSearchParams();
  if (params.status) {
    search.set("status", params.status);
  }
  if (params.cursor) {
    search.set("cursor", params.cursor);
  }
  if (params.limit !== undefined) {
    search.set("limit", String(params.limit));
  }
  const qs = search.toString();
  return requestJson<AdminProductListResponse>(qs ? `products?${qs}` : "products");
}

export function fetchAdminProductDetail(productId: string): Promise<AdminProductDetailResponse> {
  return requestJson<AdminProductDetailResponse>(`products/${encodeURIComponent(productId)}`);
}

export function searchAdminCharacters(params: {
  query?: string;
  workId?: string;
  cursor?: string;
  limit?: number;
}): Promise<AdminCharacterSearchResponse> {
  const search = new URLSearchParams();
  if (params.query !== undefined) {
    search.set("query", params.query);
  }
  if (params.workId) {
    search.set("work_id", params.workId);
  }
  if (params.cursor) {
    search.set("cursor", params.cursor);
  }
  if (params.limit !== undefined) {
    search.set("limit", String(params.limit));
  }
  const qs = search.toString();
  return requestJson<AdminCharacterSearchResponse>(qs ? `characters?${qs}` : "characters");
}

export function approveAdminCandidate(productId: string, subject: string): Promise<void> {
  return requestNoContent(
    `products/${encodeURIComponent(productId)}/candidates/${encodeURIComponent(subject)}/approve`,
    {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: "{}",
    },
  );
}

export function rejectAdminCandidate(productId: string, subject: string): Promise<void> {
  return requestNoContent(
    `products/${encodeURIComponent(productId)}/candidates/${encodeURIComponent(subject)}/reject`,
    {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: "{}",
    },
  );
}

export function addManualAdminCharacter(
  productId: string,
  characterId: string,
): Promise<AdminCandidateItem> {
  return requestJson<AdminCandidateItem>(`products/${encodeURIComponent(productId)}/characters`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ character_id: characterId }),
  });
}

export function deleteManualAdminCharacter(productId: string, characterId: string): Promise<void> {
  return requestNoContent(
    `products/${encodeURIComponent(productId)}/characters/${encodeURIComponent(characterId)}`,
    {
      method: "DELETE",
    },
  );
}

export function completeAdminProductReview(productId: string): Promise<void> {
  return requestNoContent(`products/${encodeURIComponent(productId)}/complete`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: "{}",
  });
}

export function fetchEvaluationSummary(): Promise<EvaluationSummaryResponse> {
  return requestJson<EvaluationSummaryResponse>("evaluation/summary");
}

export function setEvaluationBucket(workId: string, bucket: EvaluationBucketName): Promise<void> {
  return requestNoContent(`evaluation/buckets/${encodeURIComponent(workId)}`, {
    method: "PUT",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ bucket }),
  });
}

export function deleteEvaluationBucket(workId: string): Promise<void> {
  return requestNoContent(`evaluation/buckets/${encodeURIComponent(workId)}`, {
    method: "DELETE",
  });
}
