"use client";

import Link from "next/link";
import { useCallback, useEffect, useState } from "react";

import {
  type AdminProductSummary,
  deleteEvaluationBucket,
  type EvaluationBucketName,
  type EvaluationSummaryResponse,
  fetchAdminProducts,
  fetchEvaluationSummary,
  setEvaluationBucket,
} from "./api";

const BUCKET_LABELS: Record<EvaluationBucketName | "no_work", string> = {
  popular: "人気作 (popular)",
  few_shot: "少数作品 (few_shot)",
  exclude_from_training: "学習外 (exclude_from_training)",
  no_work: "作品未設定 (no_work)",
};

type StatusFilter = "all" | "pending" | "completed";

export function AdminDashboard() {
  const [statusFilter, setStatusFilter] = useState<StatusFilter>("all");
  const [cursor, setCursor] = useState<string | undefined>(undefined);
  const [products, setProducts] = useState<AdminProductSummary[]>([]);
  const [nextCursor, setNextCursor] = useState<string | null>(null);
  const [loadingProducts, setLoadingProducts] = useState(true);

  const [summary, setSummary] = useState<EvaluationSummaryResponse | null>(null);
  const [loadingSummary, setLoadingSummary] = useState(true);
  const [bucketDrafts, setBucketDrafts] = useState<Record<string, EvaluationBucketName>>({});
  const [busyWorkId, setBusyWorkId] = useState<string | null>(null);

  const [errorMessage, setErrorMessage] = useState<string | null>(null);

  const loadProducts = useCallback(async (filter: StatusFilter, next: string | undefined) => {
    setLoadingProducts(true);
    try {
      const data = await fetchAdminProducts({
        status: filter === "all" ? undefined : filter,
        cursor: next,
        limit: 50,
      });
      setProducts(data.items);
      setNextCursor(data.next_cursor ?? null);
    } catch (error) {
      setErrorMessage(error instanceof Error ? error.message : "商品一覧の取得に失敗しました");
    } finally {
      setLoadingProducts(false);
    }
  }, []);

  const loadSummary = useCallback(async () => {
    setLoadingSummary(true);
    try {
      const data = await fetchEvaluationSummary();
      setSummary(data);
      const nextDrafts: Record<string, EvaluationBucketName> = {};
      for (const work of data.works) {
        nextDrafts[work.work_id] = work.bucket as EvaluationBucketName;
      }
      setBucketDrafts(nextDrafts);
    } catch (error) {
      setErrorMessage(
        error instanceof Error ? error.message : "評価データサマリーの取得に失敗しました",
      );
    } finally {
      setLoadingSummary(false);
    }
  }, []);

  useEffect(() => {
    void loadProducts(statusFilter, cursor);
  }, [statusFilter, cursor, loadProducts]);

  useEffect(() => {
    void loadSummary();
  }, [loadSummary]);

  const handleStatusChange = (nextFilter: StatusFilter) => {
    setErrorMessage(null);
    setCursor(undefined);
    setStatusFilter(nextFilter);
  };

  const handleSaveBucket = async (workId: string) => {
    const bucket = bucketDrafts[workId];
    if (!bucket) return;
    setErrorMessage(null);
    setBusyWorkId(workId);
    try {
      await setEvaluationBucket(workId, bucket);
      await loadSummary();
    } catch (error) {
      setErrorMessage(error instanceof Error ? error.message : "バケット上書きに失敗しました");
    } finally {
      setBusyWorkId(null);
    }
  };

  const handleResetBucket = async (workId: string) => {
    setErrorMessage(null);
    setBusyWorkId(workId);
    try {
      await deleteEvaluationBucket(workId);
      await loadSummary();
    } catch (error) {
      setErrorMessage(
        error instanceof Error ? error.message : "自動バケットへの戻しに失敗しました",
      );
    } finally {
      setBusyWorkId(null);
    }
  };

  return (
    <div className="admin-stack">
      {errorMessage ? (
        <div role="alert" className="admin-alert">
          <strong>エラー:</strong> {errorMessage}
        </div>
      ) : null}

      <section className="admin-card" aria-labelledby="evaluation-summary-heading">
        <div className="admin-section-head">
          <h2 id="evaluation-summary-heading">評価データサマリー</h2>
          <button
            type="button"
            className="admin-btn admin-btn-secondary"
            onClick={() => {
              setErrorMessage(null);
              void loadSummary();
            }}
            disabled={loadingSummary}
          >
            再読み込み
          </button>
        </div>

        {loadingSummary && !summary ? (
          <p>読み込み中...</p>
        ) : summary ? (
          <>
            <div className="admin-metrics">
              <div className="admin-metric">
                <span className="admin-metric-label">確認完了合計</span>
                <strong className="admin-metric-value" data-testid="completed-total">
                  {summary.completed_total}
                </strong>
              </div>
              <div className="admin-metric">
                <span className="admin-metric-label">{BUCKET_LABELS.popular}</span>
                <strong className="admin-metric-value" data-testid="bucket-count-popular">
                  {summary.by_bucket.popular}
                </strong>
              </div>
              <div className="admin-metric">
                <span className="admin-metric-label">{BUCKET_LABELS.few_shot}</span>
                <strong className="admin-metric-value" data-testid="bucket-count-few_shot">
                  {summary.by_bucket.few_shot}
                </strong>
              </div>
              <div className="admin-metric">
                <span className="admin-metric-label">{BUCKET_LABELS.exclude_from_training}</span>
                <strong
                  className="admin-metric-value"
                  data-testid="bucket-count-exclude_from_training"
                >
                  {summary.by_bucket.exclude_from_training}
                </strong>
              </div>
              <div className="admin-metric">
                <span className="admin-metric-label">{BUCKET_LABELS.no_work}</span>
                <strong className="admin-metric-value" data-testid="bucket-count-no_work">
                  {summary.by_bucket.no_work}
                </strong>
              </div>
            </div>

            <h3>作品バケット分布</h3>
            {summary.works.length === 0 ? (
              <p className="admin-muted">対象の作品はまだありません。</p>
            ) : (
              <div className="admin-table-wrap">
                <table className="admin-table">
                  <thead>
                    <tr>
                      <th>作品</th>
                      <th>総商品数</th>
                      <th>完了数</th>
                      <th>決定元</th>
                      <th>バケット</th>
                      <th>操作</th>
                    </tr>
                  </thead>
                  <tbody>
                    {summary.works.map((work) => {
                      const draft =
                        bucketDrafts[work.work_id] ?? (work.bucket as EvaluationBucketName);
                      const isBusy = busyWorkId === work.work_id;
                      return (
                        <tr key={work.work_id} data-testid={`work-bucket-row-${work.work_id}`}>
                          <td>{work.work_name}</td>
                          <td>{work.product_count}</td>
                          <td>{work.completed_count}</td>
                          <td>
                            <span
                              className={`admin-badge ${work.bucket_source === "manual" ? "admin-badge-manual" : "admin-badge-auto"}`}
                            >
                              {work.bucket_source === "manual" ? "手動 (manual)" : "自動 (auto)"}
                            </span>
                          </td>
                          <td>
                            <select
                              aria-label={`${work.work_name} のバケット`}
                              value={draft}
                              onChange={(e) =>
                                setBucketDrafts((prev) => ({
                                  ...prev,
                                  [work.work_id]: e.target.value as EvaluationBucketName,
                                }))
                              }
                              disabled={isBusy}
                            >
                              <option value="popular">popular</option>
                              <option value="few_shot">few_shot</option>
                              <option value="exclude_from_training">exclude_from_training</option>
                            </select>
                          </td>
                          <td>
                            <div className="admin-actions">
                              <button
                                type="button"
                                className="admin-btn admin-btn-primary"
                                onClick={() => void handleSaveBucket(work.work_id)}
                                disabled={isBusy}
                              >
                                上書き保存
                              </button>
                              <button
                                type="button"
                                className="admin-btn admin-btn-secondary"
                                onClick={() => void handleResetBucket(work.work_id)}
                                disabled={isBusy || work.bucket_source !== "manual"}
                              >
                                自動に戻す
                              </button>
                            </div>
                          </td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
            )}
          </>
        ) : null}
      </section>

      <section className="admin-card" aria-labelledby="products-heading">
        <div className="admin-section-head">
          <h2 id="products-heading">確認対象商品一覧</h2>
          <fieldset className="admin-filter-group" aria-label="確認ステータス絞り込み">
            <button
              type="button"
              className={`admin-btn ${statusFilter === "all" ? "admin-btn-primary" : "admin-btn-secondary"}`}
              aria-pressed={statusFilter === "all"}
              onClick={() => handleStatusChange("all")}
            >
              すべて
            </button>
            <button
              type="button"
              className={`admin-btn ${statusFilter === "pending" ? "admin-btn-primary" : "admin-btn-secondary"}`}
              aria-pressed={statusFilter === "pending"}
              onClick={() => handleStatusChange("pending")}
            >
              未確認 (pending)
            </button>
            <button
              type="button"
              className={`admin-btn ${statusFilter === "completed" ? "admin-btn-primary" : "admin-btn-secondary"}`}
              aria-pressed={statusFilter === "completed"}
              onClick={() => handleStatusChange("completed")}
            >
              確認完了 (completed)
            </button>
          </fieldset>
        </div>

        {loadingProducts ? (
          <p>読み込み中...</p>
        ) : products.length === 0 ? (
          <p className="admin-muted">該当する商品はありません。</p>
        ) : (
          <div className="admin-table-wrap">
            <table className="admin-table">
              <thead>
                <tr>
                  <th>商品名</th>
                  <th>作品</th>
                  <th>状態</th>
                  <th>候補数</th>
                  <th>未判定</th>
                  <th>完了情報</th>
                </tr>
              </thead>
              <tbody>
                {products.map((product) => (
                  <tr key={product.product_id}>
                    <td>
                      <Link href={`/admin/products/${product.product_id}`}>{product.name}</Link>
                    </td>
                    <td>{product.work_name ?? "作品未設定"}</td>
                    <td>
                      <span
                        className={`admin-badge ${product.review_status === "completed" ? "admin-badge-completed" : "admin-badge-pending"}`}
                      >
                        {product.review_status === "completed" ? "確認完了" : "未確認"}
                      </span>
                    </td>
                    <td>{product.candidate_count}</td>
                    <td>{product.unjudged_count}</td>
                    <td>
                      {product.completed_by
                        ? `${product.completed_by} (${product.completed_at ?? ""})`
                        : "—"}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}

        <div className="admin-pagination">
          {cursor ? (
            <button
              type="button"
              className="admin-btn admin-btn-secondary"
              onClick={() => {
                setErrorMessage(null);
                setCursor(undefined);
              }}
            >
              先頭に戻る
            </button>
          ) : null}
          {nextCursor ? (
            <button
              type="button"
              className="admin-btn admin-btn-secondary"
              onClick={() => {
                setErrorMessage(null);
                setCursor(nextCursor);
              }}
            >
              次のページ
            </button>
          ) : null}
        </div>
      </section>
    </div>
  );
}
