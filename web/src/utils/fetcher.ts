import axios from "axios";
let csrfToken: string | null = null;
export function clearAuthToken() {
  csrfToken = null;
  window.dispatchEvent(new Event("wol-auth-cleared"));
}
const fetcher = axios.create({
  baseURL: "/api",
  timeout: 20000,
  withCredentials: true,
  headers: { "Content-Type": "application/json" },
});
fetcher.interceptors.request.use((config) => {
  if (config.method !== "get" && csrfToken)
    config.headers.set("X-CSRF-Token", csrfToken);
  return config;
});
fetcher.interceptors.response.use(
  (response) => {
    if (["/auth/info", "/auth/login"].includes(response.config.url || "")) {
      if (!response.data?.authenticated && csrfToken) clearAuthToken();
      csrfToken = response.data?.csrf_token || null;
    }
    return response.data;
  },
  (error) => {
    if (error.response?.status === 401 && error.config?.url !== "/auth/login") {
      clearAuthToken();
      window.dispatchEvent(new Event("wol-auth-changed"));
      window.dispatchEvent(new Event("wol-auth-required"));
    }
    return Promise.reject(error);
  },
);
export default fetcher;
