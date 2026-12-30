import { useEffect, useRef, useState } from "react";
import { get } from "lodash-es";
import fetcher from "@/utils/fetcher";
import useMessage from "./useMessage";

export type PowerAction = "shutdown" | "restart";
export const powerLabels = { shutdown: "关机", restart: "重启" };
export interface PowerRecord {
  id: string;
  action: PowerAction;
  created_at: number;
  status: "pending" | "sending" | "tracking" | "offline" | "restarted" | "canceled" | "failed" | "unknown";
  message: string;
}
interface PowerSnapshot {
  history: PowerRecord[];
  remaining_seconds: number;
}
export interface PowerReply {
  accepted: boolean;
  message: string;
}

// 倒计时由树莓派持有。页面只按剩余时间插值显示，绝不在计时结束时自行发指令。
export function usePower(mac: string, enabled: boolean) {
  const message = useMessage();
  const [history, setHistory] = useState<PowerRecord[]>();
  const [unavailable, setUnavailable] = useState(false);
  const [deadline, setDeadline] = useState(0);
  const [now, setNow] = useState(Date.now);
  const [sending, setSending] = useState(false);
  const busy = useRef(false);
  const [revision, setRevision] = useState(0);
  const refresh = () => setRevision((v) => v + 1);

  useEffect(() => {
    setHistory(undefined);
    setUnavailable(false);
    setDeadline(0);
  }, [mac, enabled]);

  useEffect(() => {
    if (!enabled) return;
    const controller = new AbortController();
    let timer: ReturnType<typeof setTimeout>;
    let inFlight = false;
    const update = async () => {
      if (inFlight || document.hidden) return;
      clearTimeout(timer);
      inFlight = true;
      let interval = 5000;
      try {
        const snapshot = await fetcher.get<unknown, PowerSnapshot>("/device/power/status", {
          params: { mac }, signal: controller.signal, timeout: 7000,
        });
        if (controller.signal.aborted) return;
        const latest = snapshot.history[0];
        const pending = latest?.status === "pending";
        if (pending || latest?.status === "sending") interval = 1500;
        const received = Date.now();
        setNow(received);
        setDeadline(pending ? received + snapshot.remaining_seconds * 1000 : 0);
        setHistory(snapshot.history);
        setUnavailable(false);
      } catch {
        if (!controller.signal.aborted) setUnavailable(true);
      } finally {
        inFlight = false;
        if (!controller.signal.aborted) timer = setTimeout(update, interval);
      }
    };
    void update();
    document.addEventListener("visibilitychange", update);
    return () => {
      controller.abort();
      clearTimeout(timer);
      document.removeEventListener("visibilitychange", update);
    };
  }, [mac, enabled, revision]);

  useEffect(() => {
    if (!deadline) return;
    const timer = setInterval(() => setNow(Date.now()), 250);
    return () => clearInterval(timer);
  }, [deadline]);

  const latest = enabled ? history?.[0] : undefined;
  const active = latest && ["pending", "sending", "tracking"].includes(latest.status) ? latest : undefined;
  const seconds = Math.max(0, Math.ceil((deadline - now) / 1000));

  // 请求超时也重新查询服务端，不自动重发有副作用的操作。
  const send = async (request: { action: PowerAction; delay_seconds: 0 | 30 } | { id: string }) => {
    if (busy.current || !enabled) return;
    busy.current = true;
    setSending(true);
    try {
      const cancel = "id" in request;
      const result = await fetcher.post<unknown, PowerReply>(
        cancel ? "/device/power/cancel" : "/device/power",
        cancel ? { mac, ...request } : { mac, ...request, confirmed: true },
      );
      if (result.accepted) message.success(result.message);
      else message.warning(result.message);
    } catch (error) {
      message.error(get(error, "response.data.message", "结果未确认，请核对操作历史，避免重复执行"));
    } finally {
      busy.current = false;
      setSending(false);
      refresh();
    }
  };

  return { history, active, seconds, sending, unavailable, send, refresh };
}
