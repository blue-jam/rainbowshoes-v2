import { ProductReviewDetail } from "../../../../src/admin/ProductReviewDetail";

export const dynamic = "force-dynamic";

export default async function AdminProductDetailPage({
  params,
}: {
  params: Promise<{ id: string }>;
}) {
  const { id } = await params;
  return <ProductReviewDetail productId={id} />;
}
