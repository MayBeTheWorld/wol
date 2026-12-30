import { useCallback, useEffect, useState } from "react";
import { Form, Input, Modal, InputNumber, Select, Checkbox, Alert, Button } from "antd";
import { PowerReply } from "@/hooks/usePower";
import { get } from "lodash-es";
import { Device } from "@/types/device";
import useMessage from "@/hooks/useMessage";
import { useAddDevice, useUpdateDevice } from "@/hooks/useDevices";
import { requestLogin, useAuth } from "@/hooks/useAuth";
import fetcher from "@/utils/fetcher";

export type DeviceEditModel = Omit<Device, "uid"> & { enableSSH?: boolean };

export interface DeviceEditProps {
  device?: Device | null;
  open: boolean;
  onOk: () => unknown;
  onCancel: () => unknown;
}

export default function DeviceEdit({
  device,
  open,
  onOk,
  onCancel,
}: DeviceEditProps) {
  const [form] = Form.useForm<DeviceEditModel>();
  const message = useMessage();
  const { requireAuth } = useAuth();
  const [loadedMac, setLoadedMac] = useState<string | null>(null);
  const [snapshotLoading, setSnapshotLoading] = useState(false);
  const [testing, setTesting] = useState(false);
  const [changed, setChanged] = useState(false);
  const [testResult, setTestResult] = useState<PowerReply>();
  const originalMac = device?.mac;
  const snapshotReady = loadedMac === (originalMac ?? "__new__");
  const enableSSH = Form.useWatch("enableSSH", form);
  const { isMutating: addDeviceLoading, trigger: addDevice } = useAddDevice({
    onSuccess: () => {
      onOk();
      message.success("添加成功");
    },
    onError: (err) => {
      message.error(get(err, "response.data.message", "添加失败"));
    },
  });
  const { isMutating: updateDeviceLoading, trigger: updateDevice } =
    useUpdateDevice({
      onSuccess: () => {
        onOk();
        message.success("保存成功");
      },
      onError: (err) => {
        message.error(get(err, "response.data.message", "保存失败"));
      },
    });

  const loading = addDeviceLoading || updateDeviceLoading || testing;

  // 后端仅读取已保存设备的 SSH 配置，避免将表单中的地址或路径作为命令参数。
  const testConnection = async () => {
    if (!originalMac || changed || loading || !requireAuth()) return;
    setTesting(true);
    setTestResult(undefined);
    try {
      const result = await fetcher.post<unknown, PowerReply>("/device/power/test", { mac: originalMac });
      setTestResult(result);
    } catch (error) {
      setTestResult({
        accepted: false,
        message: get(error, "response.data.message", "连接测试失败，请检查网络或 SSH 配置"),
      });
    } finally {
      setTesting(false);
    }
  };

  const onFinish = useCallback(() => {
    if (!snapshotReady || snapshotLoading || !requireAuth()) return;
    const deviceModel = form.getFieldsValue();
    const { enableSSH: enabled, ...fields } = deviceModel;
    const payload = { ...fields, ssh: enabled ? fields.ssh : null };
    if (device) {
      void updateDevice({
        ...payload,
        mac: deviceModel.mac.toUpperCase(),
        uid: device.uid,
      }).catch(() => undefined);
    } else {
      void addDevice(payload).catch(() => undefined);
    }
  }, [
    form,
    device,
    updateDevice,
    addDevice,
    requireAuth,
    snapshotReady,
    snapshotLoading,
  ]);

  useEffect(() => {
    setLoadedMac(null);
    setChanged(false);
    setTestResult(undefined);
    setSnapshotLoading(false);
    if (!open) return;
    let cancelled = false;
    form.resetFields();
    if (!originalMac) {
      setLoadedMac("__new__");
      return;
    }
    setSnapshotLoading(true);
    const load = async () => {
      try {
        const current = await fetcher.get<unknown, Device[]>("/device/all");
        if (cancelled) return;
        const target = current.find(
          (item) => item.mac.toUpperCase() === originalMac.toUpperCase(),
        );
        if (!target) throw new Error("设备配置已变化，请刷新后重试");
        // The public response explicitly carries this marker and omits SSH.
        // Never initialize an editable snapshot from that redacted response.
        if (Object.prototype.hasOwnProperty.call(target, "power_configured")) {
          requestLogin();
          throw new Error("请登录后重新打开设备编辑");
        }
        form.setFieldsValue({
          name: target.name,
          mac: target.mac.toUpperCase(),
          ip: target.ip,
          netmask: target.netmask,
          port: target.port,
          detection_ports: target.detection_ports ?? [],
          enableSSH: !!target.ssh,
          ssh: target.ssh ?? {
            username: "",
            port: 22,
            identity_file: "/home/pi/.ssh/wol_control",
            known_hosts_file: "/home/pi/.ssh/wol_known_hosts",
          },
        });
        setLoadedMac(originalMac);
      } catch (error) {
        if (cancelled) return;
        message.error(
          error instanceof Error ? error.message : "无法读取设备配置，请重试",
        );
        onCancel();
      } finally {
        if (!cancelled) setSnapshotLoading(false);
      }
    };
    void load();
    return () => {
      cancelled = true;
    };
  }, [open, originalMac, form, message, onCancel]);

  return (
    <Modal
      title={device ? "编辑设备" : "添加设备"}
      open={open}
      onOk={form.submit}
      onCancel={onCancel}
      closable={!loading}
      maskClosable={false}
      keyboard={false}
      okButtonProps={{
        loading: loading || snapshotLoading,
        disabled: !snapshotReady || snapshotLoading,
      }}
      cancelButtonProps={{
        loading,
      }}
    >
      <Form
        disabled={loading || snapshotLoading || !snapshotReady}
        form={form}
        name={device?.mac}
        layout="vertical"
        autoComplete="off"
        onFinish={onFinish}
        onValuesChange={() => {
          setChanged(true);
          setTestResult(undefined);
        }}
        scrollToFirstError
      >
        <Form.Item
          label="设备名"
          name="name"
          required
          validateFirst
          rules={[
            {
              type: "string",
              required: true,
              message: "请填写设备名",
            },
            {
              type: "string",
              max: 30,
              message: "设备名长度不得超过 30 个字符",
            },
          ]}
        >
          <Input showCount maxLength={30} placeholder="设备名" />
        </Form.Item>
        <Form.Item
          label="MAC 地址"
          name="mac"
          required
          validateFirst
          rules={[
            {
              type: "string",
              required: true,
              message: "请输入 MAC 地址",
            },
            {
              type: "string",
              pattern: /^([A-Fa-f0-9]{2}:){5}[A-Fa-f0-9]{2}$/,
              message: "请输入正确的 MAC 地址",
            },
          ]}
        >
          <Input showCount placeholder="AA:BB:CC:DD:EE:FF" />
        </Form.Item>
        <Form.Item
          label="IP 地址"
          name="ip"
          required
          validateFirst
          rules={[
            {
              type: "string",
              required: true,
              message: "请输入 IP 地址",
            },
            {
              type: "string",
              pattern: /^(\d{1,3}\.){3}\d{1,3}$/,
              message: "请输入正确的 IP 地址",
            },
          ]}
        >
          <Input showCount placeholder="192.168.1.1" />
        </Form.Item>
        <Form.Item
          label="子网掩码"
          name="netmask"
          required
          validateFirst
          rules={[
            {
              type: "string",
              pattern: /^(\d{1,3}\.){3}\d{1,3}$/,
              message: "请输入正确的子网掩码",
            },
          ]}
          initialValue="255.255.255.0"
        >
          <Input showCount placeholder="255.255.255.0" />
        </Form.Item>
        <Form.Item
          label="端口号"
          name="port"
          required
          validateFirst
          rules={[
            {
              type: "number",
              required: true,
              message: "请输入端口号",
            },
            {
              type: "number",
              min: 0,
              max: 65535,
              message: "请输入正确端口号",
            },
          ]}
          initialValue={9}
        >
          <InputNumber min={0} max={65535} />
        </Form.Item>
        <Form.Item
          name="detection_ports"
          label="检测 TCP 端口（可选）"
          extra="Ping 始终检测；填写已开启的服务端口，与唤醒端口独立。"
          normalize={(v: (string | number)[]) => v.map(Number)}
          rules={[
            {
              validator: async (_, v: number[] = []) => {
                if (
                  v.length > 8 ||
                  v.some((n) => !Number.isInteger(n) || n < 1 || n > 65535)
                )
                  throw new Error("最多 8 个 1–65535 的端口");
              },
            },
          ]}
        >
          <Select mode="tags" tokenSeparators={[","]} />
        </Form.Item>
        <Form.Item name="enableSSH" valuePropName="checked">
          <Checkbox>启用 SSH 关机和重启</Checkbox>
        </Form.Item>
        {enableSSH && (
          <>
            <Alert
              type="info"
              showIcon
              message="使用专用 SSH 账户和已验证的主机密钥，仅授予正常关机、重启所需权限。"
            />
            <Form.Item
              name={["ssh", "username"]}
              label="SSH 用户名"
              rules={[{ required: true, message: "请输入 SSH 用户名" }]}
            >
              <Input />
            </Form.Item>
            <Form.Item
              name={["ssh", "port"]}
              label="SSH 端口"
              initialValue={22}
              rules={[{ required: true, type: "number", min: 1, max: 65535 }]}
            >
              <InputNumber min={1} max={65535} />
            </Form.Item>
            <Form.Item
              name={["ssh", "identity_file"]}
              label="树莓派上的私钥路径"
              initialValue="/home/pi/.ssh/wol_control"
              rules={[{ required: true, message: "请输入私钥路径" }]}
            >
              <Input />
            </Form.Item>
            <Form.Item
              name={["ssh", "known_hosts_file"]}
              label="已验证主机密钥文件路径"
              initialValue="/home/pi/.ssh/wol_known_hosts"
              rules={[{ required: true, message: "请输入主机密钥文件路径" }]}
            >
              <Input />
            </Form.Item>
            <Form.Item extra={!originalMac || changed ? "请先保存设备，再重新打开编辑窗口测试连接。" : "测试已保存的 SSH 配置，不会关机或重启。"}>
              <Button
                htmlType="button"
                disabled={!originalMac || changed || !snapshotReady || snapshotLoading || loading}
                loading={testing}
                onClick={testConnection}
              >
                测试连接
              </Button>
            </Form.Item>
            {testResult && (
              <Alert
                type={testResult.accepted ? "success" : "error"}
                showIcon
                message={testResult.accepted ? "SSH 连接可用" : "SSH 连接不可用"}
                description={testResult.message}
              />
            )}
          </>
        )}
      </Form>
    </Modal>
  );
}
