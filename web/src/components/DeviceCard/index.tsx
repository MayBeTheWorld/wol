import { useCallback, useEffect, useRef, useState } from "react";
import { Dropdown, MenuProps, Popover, theme } from "antd";
import {
  CopyOutlined,
  DeleteOutlined,
  EditOutlined,
  InfoCircleOutlined,
  LoadingOutlined,
  MoreOutlined,
  PoweroffOutlined,
} from "@ant-design/icons";

import { get } from "lodash-es";
import { Device, DetectionResult } from "@/types/device";
import useMessage from "@/hooks/useMessage";
import useModal from "@/hooks/useModal";
import DeviceEdit from "../DeviceEdit";
import useBoolean from "@/hooks/useBoolean";
import { useDeleteDevice, useWakeDevice } from "@/hooks/useDevices";
import styles from "./index.module.less";
import fetcher from "@/utils/fetcher";
import copy from "copy-to-clipboard";
import { useAuth } from "@/hooks/useAuth";

export interface DeviceCardProps {
  device: Device;
}

export default function DeviceCard({ device }: DeviceCardProps) {
  const { token } = theme.useToken();
  const message = useMessage();
  const modal = useModal();
  const [open, actions] = useBoolean(false);

  const { data: auth } = useAuth();

  const [status, setStatus] = useState<DetectionResult | null>(null);
  const [wakeUntil, setWakeUntil] = useState(0);
  const [lastOnline, setLastOnline] = useState("");
  const [wakeNote, setWakeNote] = useState("");
  const [detailsOpen, setDetailsOpen] = useState(false);
  const failures = useRef(0);
  const detectionKey = JSON.stringify([
    device.ip,
    device.mac,
    device.detection_ports ?? [],
  ]);
  useEffect(() => {
    failures.current = 0;
    setStatus(null);
    setLastOnline("");
    setWakeUntil(0);
    setWakeNote("");
    setDetailsOpen(false);
  }, [detectionKey]);
  useEffect(() => {
    if (!detailsOpen) return;
    const closeOnEscape = (event: KeyboardEvent) => {
      if (event.key === "Escape") setDetailsOpen(false);
    };
    document.addEventListener("keydown", closeOnEscape);
    return () => document.removeEventListener("keydown", closeOnEscape);
  }, [detailsOpen]);
  useEffect(() => {
    let disposed = false,
      running = false;
    let timer: ReturnType<typeof setTimeout>;

    const check = async () => {
      clearTimeout(timer);
      if (disposed || document.hidden || running) return;
      running = true;
      try {
        const result = await fetcher.get<unknown, DetectionResult>(
          `/device/status/${device.ip}?mac=${encodeURIComponent(device.mac)}`,
          { timeout: 12000 },
        );
        if (disposed) return;
        if (result.state === "Offline") {
          failures.current++;
          setStatus(
            failures.current >= 3
              ? result
              : {
                  ...result,
                  state: "Unknown",
                  detail: `暂未响应，正在确认（${failures.current}/3）`,
                },
          );
        } else {
          failures.current = 0;
          setStatus(result);
          if (result.state === "Online") {
            setLastOnline(new Date().toLocaleString());
            if (wakeUntil) {
              setWakeUntil(0);
              setWakeNote("已检测到设备在线");
            }
          }
        }
      } catch {
        if (!disposed) {
          failures.current = 0;
          setStatus({
            state: "Error",
            detail: "检测请求失败，请检查网络或认证",
            actual_mac: null,
            identity_verified: false,
          });
        }
      } finally {
        running = false;
        if (!disposed)
          timer = setTimeout(check, wakeUntil > Date.now() ? 3000 : 10000);
      }
    };
    const visible = () => {
      if (document.hidden) clearTimeout(timer);
      else void check();
    };
    document.addEventListener("visibilitychange", visible);
    void check();
    return () => {
      disposed = true;
      clearTimeout(timer);
      document.removeEventListener("visibilitychange", visible);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [detectionKey, wakeUntil]);
  useEffect(() => {
    if (!wakeUntil) return;
    const t = setTimeout(
      () => {
        setWakeUntil(0);
        setWakeNote("尚未检测到设备上线，可重试");
      },
      Math.max(0, wakeUntil - Date.now()),
    );
    return () => clearTimeout(t);
  }, [wakeUntil]);
  const { isMutating: isWaking, trigger: wakeDevice } = useWakeDevice({
    onSuccess: () => {
      setWakeUntil(Date.now() + 120000);
      setWakeNote("唤醒包已发送，等待上线（最长 2 分钟）");
      message.success("唤醒包已发送");
    },
    onError: (err) => {
      message.error(get(err, "response.data.message", "唤醒包发送失败"));
    },
  });

  const { trigger: deleteDevice } = useDeleteDevice({
    onSuccess: () => {
      message.success("删除成功");
    },
    onError: (err) => {
      message.error(get(err, "response.data.message", "删除失败"));
    },
  });

  const onWake = useCallback(() => {
    if (isWaking) {
      return;
    }
    void wakeDevice(device).catch(() => undefined);
  }, [isWaking, device, wakeDevice]);

  const items: MenuProps["items"] = [
    {
      key: "edit",
      icon: <EditOutlined />,
      label: "编辑",
      onClick: actions.setTrue,
    },
    {
      key: "copy-curl",
      icon: <CopyOutlined />,
      label: "拷贝 cURL",
      onClick: () => {
        const url = `${window.location.origin}/api/device/wake`;
        const body = JSON.stringify({
          ip: device.ip,
          port: device.port,
          mac: device.mac,
          netmask: device.netmask,
        });
        const token = auth ? `${auth.username}:${auth.password}` : "";
        const curlArgs = [
          `-X POST '${url}'`,
          `-H 'Content-Type: application/json'`,
          token ? `-H 'Authorization: Basic ${window.btoa(token)}'` : "",
          `--data-raw '${body}'`,
        ].filter(Boolean);

        copy(`curl ${curlArgs.join(" \\\n  ")}`);
        message.success("cURL 已复制到剪贴板");
      },
    },
    {
      key: "delete",
      icon: <DeleteOutlined />,
      label: "删除",
      onClick: () => {
        modal.confirm({
          title: "删除",
          content: `确认删除设备 ${device.name} 吗？`,
          onOk: () => deleteDevice(device),
        });
      },
    },
  ];

  const statusLabel = status
    ? {
        Online: "在线",
        Offline: "不可达",
        Mismatch: "地址不匹配",
        Unknown: "检测中",
        Error: "检测异常",
      }[status.state]
    : "检测中";
  const waitingForWake =
    wakeUntil > 0 &&
    status?.state !== "Online" &&
    status?.state !== "Mismatch" &&
    status?.state !== "Error";
  const statusDetails = (
    <div className={styles.statusDetails}>
      <div>{status?.detail || "正在检查设备状态"}</div>
      {status?.detected_ip && status.detected_ip !== device.ip && (
        <div>配置 IP：{device.ip}；当前检测 IP：{status.detected_ip}</div>
      )}
      {status?.state === "Online" && !status.identity_verified && (
        <div>身份未核验</div>
      )}
      {lastOnline && <div>最近检测在线：{lastOnline}</div>}
      {wakeNote && <div>{wakeNote}</div>}
    </div>
  );

  return (
    <>
      <div
        className={styles.device}
        style={{
          backgroundColor: token.colorBgContainer,
          border: `1px solid ${token.colorBorderSecondary}`,
        }}
      >
        <div
          className={styles.switch}
          role="button"
          tabIndex={0}
          onClick={onWake}
          aria-label={`唤醒 ${device.name}`}
          onKeyDown={(e) => {
            if (e.key === "Enter" || e.key === " ") {
              e.preventDefault();
              onWake();
            }
          }}
          style={{ color: token.colorWarning }}
        >
          <PoweroffOutlined />
        </div>
        <div className={styles.info}>
          <div className={styles.name} title={device.name}>{device.name}</div>
          <div className={styles.mac}>{device.mac}</div>
          <div className={styles.address}>配置 IP：{device.ip}</div>
          <div
            className={styles.status}
            style={{
              color:
                status?.state === "Online"
                  ? token.colorSuccess
                  : status?.state === "Mismatch" || status?.state === "Error"
                    ? token.colorError
                    : token.colorTextSecondary,
            }}
          >
            {(isWaking || !status || waitingForWake) && <LoadingOutlined />}
            <span className={styles.statusText} role="status">
              {isWaking ? "发送中" : waitingForWake ? "等待上线" : statusLabel}
            </span>
            <Popover
              title="设备状态详情"
              content={statusDetails}
              trigger="click"
              open={detailsOpen}
              onOpenChange={setDetailsOpen}
              overlayStyle={{ width: 320, maxWidth: "calc(100vw - 32px)" }}
            >
              <button
                type="button"
                className={styles.statusHelp}
                aria-label={`${device.name}：查看状态详情`}
                aria-expanded={detailsOpen}
                aria-haspopup="dialog"
              >
                <InfoCircleOutlined />
              </button>
            </Popover>
          </div>
        </div>
        <div className={styles.edit}>
          <Dropdown
            menu={{ items }}
            placement="bottomRight"
            trigger={["click"]}
            arrow={{ pointAtCenter: true }}
          >
            <div className={styles.editBtn}>
              <MoreOutlined />
            </div>
          </Dropdown>
        </div>
      </div>

      <DeviceEdit
        open={open}
        device={device}
        onOk={actions.setFalse}
        onCancel={actions.setFalse}
      />
    </>
  );
}
