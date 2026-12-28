import createClient from "openapi-fetch";

import type { paths } from "./schema";

export function apiClient(baseUrl: string) {
  return createClient<paths>({ baseUrl });
}
