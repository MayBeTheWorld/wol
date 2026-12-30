import { useEffect, useState } from "react";
import { Alert, Form, Input, Modal } from "antd";
import { get } from "lodash-es";
import useMessage from "@/hooks/useMessage";
import { authChanged, useAuth } from "@/hooks/useAuth";
import fetcher, { clearAuthToken } from "@/utils/fetcher";
export interface AuthEditProps {
  open: boolean;
  mode?: "login" | "password";
  onOk: () => unknown;
  onCancel: () => unknown;
}
export default function AuthEdit({
  open,
  mode = "login",
  onOk,
  onCancel,
}: AuthEditProps) {
  const [form] = Form.useForm();
  const [loading, setLoading] = useState(false);
  const { data: auth } = useAuth();
  const message = useMessage();
  useEffect(() => {
    form.resetFields();
  }, [open, mode, form]);
  const submit = async (values: Record<string, string>) => {
    if (!auth?.configured) return;
    setLoading(true);
    try {
      if (mode === "login") {
        await fetcher.post("/auth/login", {
          username: values.username,
          password: values.password,
        });
        message.success("登录成功，请重新选择要执行的操作");
      } else {
        await fetcher.post("/auth/password", {
          current_password: values.current_password,
          new_password: values.new_password,
        });
        clearAuthToken();
        message.success("密码已修改，请重新登录");
      }
      authChanged();
      form.resetFields();
      onOk();
    } catch (error) {
      message.error(
        get(
          error,
          "response.data.message",
          mode === "login" ? "登录失败，请检查用户名和密码" : "密码修改失败",
        ),
      );
    } finally {
      setLoading(false);
    }
  };
  return (
    <Modal
      title={mode === "login" ? "管理员登录" : "修改密码"}
      open={open}
      onOk={form.submit}
      onCancel={onCancel}
      confirmLoading={loading}
      cancelButtonProps={{ disabled: loading }}
      maskClosable={!loading}
      closable={!loading}
      keyboard={!loading}
      okText={mode === "login" ? "登录" : "修改密码"}
      okButtonProps={{ disabled: !auth?.configured }}
    >
      {auth && !auth.configured && (
        <Alert type="info" showIcon message="管理员尚未初始化" />
      )}
      <Form
        form={form}
        layout="vertical"
        onFinish={submit}
        autoComplete="off"
        style={{ marginTop: 16 }}
      >
        {mode === "login" ? (
          <>
            <Form.Item
              name="username"
              label="用户名"
              rules={[{ required: true, message: "请输入用户名" }]}
            >
              <Input autoComplete="username" />
            </Form.Item>
            <Form.Item
              name="password"
              label="密码"
              rules={[{ required: true, message: "请输入密码" }]}
            >
              <Input.Password autoComplete="current-password" />
            </Form.Item>
          </>
        ) : (
          <>
            <Form.Item
              name="current_password"
              label="当前密码"
              rules={[{ required: true, message: "请输入当前密码" }]}
            >
              <Input.Password autoComplete="current-password" />
            </Form.Item>
            <Form.Item
              name="new_password"
              label="新密码"
              rules={[
                { required: true, message: "请输入新密码" },
                {
                  validator: (_, value: string) => {
                    const bytes = new TextEncoder().encode(value || "").length;
                    return Array.from(value || "").length >= 8 && bytes <= 1024
                      ? Promise.resolve()
                      : Promise.reject(
                          new Error("新密码至少 8 个字符，最多 1024 字节"),
                        );
                  },
                },
              ]}
            >
              <Input.Password autoComplete="new-password" />
            </Form.Item>
            <Form.Item
              name="confirm_password"
              label="确认新密码"
              dependencies={["new_password"]}
              rules={[
                { required: true, message: "请再次输入新密码" },
                ({ getFieldValue }) => ({
                  validator: (_, value) =>
                    value === getFieldValue("new_password")
                      ? Promise.resolve()
                      : Promise.reject(new Error("两次密码不一致")),
                }),
              ]}
            >
              <Input.Password autoComplete="new-password" />
            </Form.Item>
          </>
        )}
      </Form>
    </Modal>
  );
}
