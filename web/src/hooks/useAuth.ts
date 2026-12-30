import { useEffect } from "react";
import useSWR, { SWRConfiguration } from "swr";
import fetcher from "@/utils/fetcher";
import { Auth } from "@/types/auth";
export function requestLogin() {
  window.dispatchEvent(new Event("wol-auth-required"));
}
export function authChanged() {
  window.dispatchEvent(new Event("wol-auth-changed"));
}
export function useAuth(config?: SWRConfiguration<Auth>) {
  const result = useSWR<Auth>(
    "/auth/info",
    (url) => fetcher.get<unknown, Auth>(url),
    { revalidateOnFocus: true, ...config },
  );
  const { mutate } = result;
  useEffect(() => {
    const refresh = () => {
      void mutate();
    };
    window.addEventListener("wol-auth-changed", refresh);
    return () => window.removeEventListener("wol-auth-changed", refresh);
  }, [mutate]);
  useEffect(() => {
    if (!result.data?.authenticated || !result.data.expires_at) return;
    const timer = setTimeout(
      () => {
        void mutate();
      },
      Math.max(1000, result.data.expires_at * 1000 - Date.now() + 100),
    );
    return () => clearTimeout(timer);
  }, [result.data?.authenticated, result.data?.expires_at, mutate]);
  return {
    ...result,
    requireAuth: () => {
      if (result.data?.authenticated) return true;
      requestLogin();
      return false;
    },
  };
}
