"use client";

import Link from "next/link";
import { useRouter } from "next/navigation";
import { type FormEvent, useCallback, useEffect, useState } from "react";

import {
  type AdminCharacterItem,
  type AdminProductDetailResponse,
  addManualAdminCharacter,
  approveAdminCandidate,
  completeAdminProductReview,
  deleteManualAdminCharacter,
  fetchAdminProductDetail,
  rejectAdminCandidate,
  searchAdminCharacters,
} from "./api";
import { HighlightedText } from "./HighlightedText";

export function ProductReviewDetail({ productId }: { productId: string }) {
  const router = useRouter();
  const [product, setProduct] = useState<AdminProductDetailResponse | null>(null);
  const [loading, setLoading] = useState(true);
  const [busyKey, setBusyKey] = useState<string | null>(null);
  const [errorMessage, setErrorMessage] = useState<string | null>(null);

  const [searchQuery, setSearchQuery] = useState("");
  const [filterSameWork, setFilterSameWork] = useState(true);
  const [searchResults, setSearchResults] = useState<AdminCharacterItem[]>([]);
  const [searching, setSearching] = useState(false);
  const [hasSearched, setHasSearched] = useState(false);

  const loadProduct = useCallback(async () => {
    setLoading(true);
    try {
      const data = await fetchAdminProductDetail(productId);
      setProduct(data);
    } catch (error) {
      setErrorMessage(error instanceof Error ? error.message : "商品詳細の取得に失敗しました");
    } finally {
      setLoading(false);
    }
  }, [productId]);

  useEffect(() => {
    void loadProduct();
  }, [loadProduct]);

  const handleJudge = async (subject: string, decision: "approve" | "reject") => {
    setErrorMessage(null);
    setBusyKey(`${decision}:${subject}`);
    try {
      if (decision === "approve") {
        await approveAdminCandidate(productId, subject);
      } else {
        await rejectAdminCandidate(productId, subject);
      }
      await loadProduct();
    } catch (error) {
      setErrorMessage(error instanceof Error ? error.message : "候補の判定に失敗しました");
    } finally {
      setBusyKey(null);
    }
  };

  const handleDeleteManual = async (characterId: string) => {
    setErrorMessage(null);
    setBusyKey(`delete:${characterId}`);
    try {
      await deleteManualAdminCharacter(productId, characterId);
      await loadProduct();
    } catch (error) {
      setErrorMessage(error instanceof Error ? error.message : "手動追加の取り消しに失敗しました");
    } finally {
      setBusyKey(null);
    }
  };

  const handleSearchCharacters = async (event: FormEvent) => {
    event.preventDefault();
    setErrorMessage(null);
    setSearching(true);
    try {
      const workId = filterSameWork && product?.work_id ? product.work_id : undefined;
      const data = await searchAdminCharacters({
        query: searchQuery,
        workId,
        limit: 20,
      });
      setSearchResults(data.items);
      setHasSearched(true);
    } catch (error) {
      setErrorMessage(error instanceof Error ? error.message : "キャラクター検索に失敗しました");
    } finally {
      setSearching(false);
    }
  };

  const handleAddCharacter = async (characterId: string) => {
    setErrorMessage(null);
    setBusyKey(`add:${characterId}`);
    try {
      await addManualAdminCharacter(productId, characterId);
      await loadProduct();
    } catch (error) {
      setErrorMessage(error instanceof Error ? error.message : "キャラクターの追加に失敗しました");
    } finally {
      setBusyKey(null);
    }
  };

  const handleComplete = async () => {
    setErrorMessage(null);
    setBusyKey("complete");
    try {
      await completeAdminProductReview(productId);
      router.push("/admin");
    } catch (error) {
      setErrorMessage(error instanceof Error ? error.message : "確認完了に失敗しました");
    } finally {
      setBusyKey(null);
    }
  };

  if (loading && !product) {
    return (
      <div className="admin-stack">
        <p>
          <Link href="/admin">← 商品一覧へ戻る</Link>
        </p>
        {errorMessage ? (
          <div role="alert" className="admin-alert">
            <strong>エラー:</strong> {errorMessage}
          </div>
        ) : (
          <p>読み込み中...</p>
        )}
      </div>
    );
  }

  if (!product) {
    return (
      <div className="admin-stack">
        <p>
          <Link href="/admin">← 商品一覧へ戻る</Link>
        </p>
        {errorMessage ? (
          <div role="alert" className="admin-alert">
            <strong>エラー:</strong> {errorMessage}
          </div>
        ) : (
          <p>商品が見つかりません。</p>
        )}
      </div>
    );
  }

  const isCompleted = product.review_status === "completed";
  const nameHighlights = product.highlights.filter((h) => h.field === "product_name");
  const detailHighlights = product.highlights.filter((h) => h.field === "detail");
  const unjudgedCount = product.candidates.filter((c) => c.judgement === null).length;
  const existingCharacterIds = new Set(
    product.candidates.filter((c) => c.subject_type === "character").map((c) => c.subject),
  );

  return (
    <div className="admin-stack">
      <div className="admin-section-head">
        <Link href="/admin">← 商品一覧へ戻る</Link>
        <span
          className={`admin-badge ${isCompleted ? "admin-badge-completed" : "admin-badge-pending"}`}
          data-testid="product-review-status"
        >
          {isCompleted ? "確認完了 (completed)" : "未確認 (pending)"}
        </span>
      </div>

      {errorMessage ? (
        <div role="alert" className="admin-alert">
          <strong>エラー:</strong> {errorMessage}
        </div>
      ) : null}

      <section className="admin-card" aria-labelledby="product-text-heading">
        <h2 id="product-text-heading">商品情報</h2>
        <p className="admin-muted">
          作品: {product.work_name ?? "作品未設定"}
          {isCompleted && product.completed_by
            ? ` / 完了: ${product.completed_by} (${product.completed_at ?? ""})`
            : ""}
        </p>
        <h3>商品名</h3>
        <p className="admin-text-box" data-testid="product-name-text">
          <HighlightedText text={product.name} ranges={nameHighlights} />
        </p>
        <h3>本文</h3>
        <div className="admin-text-box admin-prewrap" data-testid="product-detail-text">
          {product.detail_text ? (
            <HighlightedText text={product.detail_text} ranges={detailHighlights} />
          ) : (
            <span className="admin-muted">本文なし</span>
          )}
        </div>
      </section>

      <section className="admin-card" aria-labelledby="candidates-heading">
        <div className="admin-section-head">
          <h2 id="candidates-heading">候補一覧 ({product.candidates.length}件)</h2>
          {!isCompleted ? (
            <button
              type="button"
              className="admin-btn admin-btn-success"
              onClick={() => void handleComplete()}
              disabled={busyKey !== null}
            >
              確認完了にする
            </button>
          ) : null}
        </div>

        {!isCompleted && unjudgedCount > 0 ? (
          <p className="admin-muted">未判定の候補が {unjudgedCount} 件あります。</p>
        ) : null}

        {product.candidates.length === 0 ? (
          <p className="admin-muted">候補はありません。</p>
        ) : (
          <div className="admin-table-wrap">
            <table className="admin-table">
              <thead>
                <tr>
                  <th>名前</th>
                  <th>種別</th>
                  <th>一致語 / 箇所</th>
                  <th>判定</th>
                  <th>操作</th>
                </tr>
              </thead>
              <tbody>
                {product.candidates.map((cand) => {
                  const rowBusy = busyKey !== null;
                  return (
                    <tr
                      key={`${cand.subject_type}:${cand.subject}`}
                      data-testid={`candidate-row-${cand.subject}`}
                    >
                      <td>
                        {cand.name}{" "}
                        {cand.added_manually ? (
                          <span className="admin-badge admin-badge-manual">手動追加</span>
                        ) : null}
                      </td>
                      <td>{cand.subject_type === "group" ? "団体" : "キャラクター"}</td>
                      <td>
                        <code>{cand.term}</code> ({cand.kind} / {cand.field})
                      </td>
                      <td>
                        {cand.judgement === "approved"
                          ? "承認 (approved)"
                          : cand.judgement === "rejected"
                            ? "却下 (rejected)"
                            : "未判定"}
                      </td>
                      <td>
                        {isCompleted ? (
                          <span className="admin-muted">確定済み</span>
                        ) : cand.added_manually ? (
                          <button
                            type="button"
                            className="admin-btn admin-btn-danger"
                            onClick={() => void handleDeleteManual(cand.subject)}
                            disabled={rowBusy}
                          >
                            手動追加を取り消す
                          </button>
                        ) : (
                          <div className="admin-actions">
                            <button
                              type="button"
                              className={`admin-btn ${cand.judgement === "approved" ? "admin-btn-success" : "admin-btn-secondary"}`}
                              onClick={() => void handleJudge(cand.subject, "approve")}
                              disabled={rowBusy}
                            >
                              承認
                            </button>
                            <button
                              type="button"
                              className={`admin-btn ${cand.judgement === "rejected" ? "admin-btn-danger" : "admin-btn-secondary"}`}
                              onClick={() => void handleJudge(cand.subject, "reject")}
                              disabled={rowBusy}
                            >
                              却下
                            </button>
                          </div>
                        )}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}
      </section>

      {!isCompleted ? (
        <section className="admin-card" aria-labelledby="manual-add-heading">
          <h2 id="manual-add-heading">候補外キャラクターを追加</h2>
          <form className="admin-search-form" onSubmit={(e) => void handleSearchCharacters(e)}>
            <input
              type="search"
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              placeholder="キャラクター名・別名で検索"
              aria-label="キャラクター検索"
              className="admin-input"
            />
            {product.work_id ? (
              <label className="admin-checkbox">
                <input
                  type="checkbox"
                  checked={filterSameWork}
                  onChange={(e) => setFilterSameWork(e.target.checked)}
                />
                同じ作品のみ
              </label>
            ) : null}
            <button type="submit" className="admin-btn admin-btn-primary" disabled={searching}>
              検索
            </button>
          </form>

          {hasSearched ? (
            searchResults.length === 0 ? (
              <p className="admin-muted">一致するキャラクターはありません。</p>
            ) : (
              <ul className="admin-search-list">
                {searchResults.map((ch) => {
                  const alreadyAdded = existingCharacterIds.has(ch.character_id);
                  return (
                    <li key={ch.character_id} className="admin-search-item">
                      <div>
                        <strong>{ch.name}</strong>
                        <div className="admin-muted">
                          作品: {ch.works.map((w) => w.work_name).join(", ") || "なし"}
                          {ch.aliases.length > 0 ? ` / 別名: ${ch.aliases.join(", ")}` : ""}
                        </div>
                      </div>
                      <button
                        type="button"
                        className="admin-btn admin-btn-primary"
                        onClick={() => void handleAddCharacter(ch.character_id)}
                        disabled={busyKey !== null || alreadyAdded}
                      >
                        {alreadyAdded ? "追加済み" : "追加"}
                      </button>
                    </li>
                  );
                })}
              </ul>
            )
          ) : null}
        </section>
      ) : null}
    </div>
  );
}
