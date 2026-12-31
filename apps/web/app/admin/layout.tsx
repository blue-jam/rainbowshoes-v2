import Link from "next/link";
import type { ReactNode } from "react";

import "./admin.css";

export default function AdminLayout({ children }: { children: ReactNode }) {
  return (
    <div className="admin-shell">
      <header className="admin-header">
        <h1>
          <Link href="/admin">rainbowshoes 確認画面</Link>
        </h1>
      </header>
      <main>{children}</main>
    </div>
  );
}
