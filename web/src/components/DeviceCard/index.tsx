import { useCallback, useEffect, useRef, useState } from "react";
import { Alert, Button, Dropdown, List, MenuProps, Modal, Popover, theme } from "antd";
import {
  CopyOutlined,
  DeleteOutlined,
  EditOutlined,
  InfoCircleOutlined,
  HistoryOutlined,
  LoadingOutlined,
  MoreOutlined,
  PoweroffOutlined,
  StopOutlined,
  ReloadOutlined,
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
import { PowerAction, powerLabels, usePower } from "@/hooks/usePower";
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

  const { data: auth, requireAuth } = useAuth();
  const [confirmAction, setConfirmAction] = useState<PowerAction | null>(null);
  const [showHistory, setShowHistory] = useState(false);
  const power = usePower(device.mac, !!auth?.authenticated);
  const active = power.active;
  const powerBusy = power.sending || !!active;
  const countdown = active?.status === "pending";
  const label = confirmAction && powerLabels[confirmAction];
  const activeLabel = active && powerLabels[active.action];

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
    setConfirmAction(null);
    setShowHistory(false);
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
          timer = setTimeout(
            check,
            powerBusy || wakeUntil > Date.now() ? 3000 : 10000,
          );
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
  }, [detectionKey, wakeUntil, powerBusy]);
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
    if (isWaking || powerBusy) {
      return;
    }
    void wakeDevice(device).catch(() => undefined);
  }, [isWaking, device, wakeDevice, powerBusy]);

  const runPower = (action: "shutdown" | "restart") => {
    if (!requireAuth() || powerBusy) return;
    if (!device.power_configured) {
      message.warning("请先在编辑设备中配置 SSH 关机和重启");
      return;
    }
    setConfirmAction(action);
  };

  const submit = (delay_seconds: 0 | 30) => {
    if (!confirmAction || powerBusy || !requireAuth()) return;
    setWakeUntil(0);
    setWakeNote("");
    setConfirmAction(null);
    void power.send({ action: confirmAction, delay_seconds });
  };

  const items: MenuProps["items"] = [
    {
      key: "edit",
      icon: <EditOutlined />,
      label: "编辑",
      onClick: () => {
        if (requireAuth()) actions.setTrue();
      },
      disabled: powerBusy,
    },
    {
      key: "copy-curl",
      icon: <CopyOutlined />,
      label: "拷贝 cURL",
      onClick: () => {
        const url = `${window.location.origin}/api/device/wake`;
        const body = JSON.stringify({ mac: device.mac });
        const curlArgs = [
          `-X POST '${url}'`,
          `-H 'Content-Type: application/json'`,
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
        if (!requireAuth()) return;
        modal.confirm({
          title: "删除",
          content: `确认删除设备 ${device.name} 吗？`,
          onOk: () => {
            if (requireAuth()) return deleteDevice(device);
          },
        });
      },
      disabled: powerBusy,
    },
    { type: "divider" },
    {
      key: "history",
      icon: <HistoryOutlined />,
      label: "操作历史",
      onClick: () => {
        if (requireAuth()) {
          setShowHistory(true);
          power.refresh();
        }
      },
    },
    {
      key: "shutdown",
      icon: <StopOutlined />,
      danger: true,
      label: device.power_configured ? "关机" : "关机（未配置）",
      disabled: powerBusy || isWaking,
      onClick: () => runPower("shutdown"),
    },
    {
      key: "restart",
      icon: <ReloadOutlined />,
      label: device.power_configured ? "重启" : "重启（未配置）",
      disabled: powerBusy || isWaking,
      onClick: () => runPower("restart"),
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
        <div>
          配置 IP：{device.ip}；当前检测 IP：{status.detected_ip}
        </div>
      )}
      {status?.state === "Online" && !status.identity_verified && (
        <div>身份未核验</div>
      )}
      <div>远程电源控制：{device.power_configured ? "已配置，可在编辑中测试连接" : "未配置"}</div>
      {power.unavailable && <div>无法更新远程操作状态，请检查网络</div>}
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
          aria-disabled={powerBusy}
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
          <div className={styles.name} title={device.name}>
            {device.name}
          </div>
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
            {(isWaking ||
              !status ||
              waitingForWake ||
              powerBusy) && <LoadingOutlined />}
            <span className={styles.statusText} role="status">
              {power.sending
                ? "请求中"
                : active && !countdown
                  ? `等待设备${activeLabel}`
                  : isWaking
                    ? "发送中"
                    : waitingForWake
                      ? "等待上线"
                      : statusLabel}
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
          {countdown && (
            <div className={styles.countdown} style={{ color: token.colorWarningText }}>
              <strong>{power.seconds > 0 ? `${power.seconds} 秒后${activeLabel}` : "确认状态中"}</strong>
              <Button
                size="small"
                loading={power.sending}
                onClick={() => requireAuth() && void power.send({ id: active.id })}
              >
                取消{activeLabel}
              </Button>
            </div>
          )}
        </div>
        <div className={styles.edit}>
          <Dropdown
            menu={{ items }}
            placement="bottomRight"
            trigger={["click"]}
            arrow={{ pointAtCenter: true }}
          >
            <button type="button" className={styles.editBtn} aria-label={`${device.name} 更多操作`}>
              <MoreOutlined />
            </button>
          </Dropdown>
        </div>
      </div>

      <Modal
        open={!!auth?.authenticated && !!confirmAction}
        title={`确认${label}「${device.name}」？`}
        onCancel={() => setConfirmAction(null)}
        footer={[
          <Button key="cancel" onClick={() => setConfirmAction(null)}>取消</Button>,
          <Button key="now" danger disabled={powerBusy} onClick={() => submit(0)}>立即{label}</Button>,
          <Button key="later" type="primary" disabled={powerBusy} onClick={() => submit(30)}>30 秒后{label}</Button>,
        ]}
      >
        <p>请先保存工作。Windows 将正常{label}，未关闭的应用可能阻止操作。</p>
        <p>倒计时期间可在设备卡片上取消。关闭网页不会停止倒计时。</p>
      </Modal>
      <Modal
        open={!!auth?.authenticated && showHistory}
        title={`${device.name} · 最近 30 条电源操作`}
        footer={null}
        onCancel={() => setShowHistory(false)}
      >
        {power.unavailable && <Alert type="warning" message="操作记录暂时无法更新" />}
        <List
          loading={!power.history && !power.unavailable}
          dataSource={power.history}
          rowKey="id"
          locale={{ emptyText: "暂无操作记录" }}
          pagination={{ pageSize: 6, hideOnSinglePage: true, simple: true }}
          renderItem={(record) => (
            <List.Item>
              <List.Item.Meta
                title={`${new Date(record.created_at).toLocaleString()} · ${powerLabels[record.action]}`}
                description={record.message}
              />
            </List.Item>
          )}
        />
      </Modal>
      <DeviceEdit
        open={open}
        device={device}
        onOk={actions.setFalse}
        onCancel={actions.setFalse}
      />
    </>
  );
}
