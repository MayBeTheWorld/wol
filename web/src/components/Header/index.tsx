import { useCallback, useEffect, useState } from "react";
import { Dropdown, Layout, Switch, theme } from "antd";
import {
  SunOutlined,
  MoonOutlined,
  PlusCircleOutlined,
  UserOutlined,
  GithubOutlined,
} from "@ant-design/icons";
import { useSWRConfig } from "swr";
import useTheme, { ITheme } from "@/hooks/useTheme";
import { authChanged, useAuth } from "@/hooks/useAuth";
import useMessage from "@/hooks/useMessage";
import fetcher, { clearAuthToken } from "@/utils/fetcher";
import AuthEdit from "../AuthEdit";
import DeviceEdit from "../DeviceEdit";
import useBoolean from "@/hooks/useBoolean";
import styles from "./index.module.less";
export default function Header() {
  const [themeValue, setThemeValue] = useTheme();
  const [deviceEditOpen, deviceEditActions] = useBoolean(false);
  const [authEditOpen, authEditActions] = useBoolean(false);
  const [authMode, setAuthMode] = useState<"login" | "password">("login");
  const { data: auth, requireAuth } = useAuth();
  const { mutate } = useSWRConfig();
  const message = useMessage();
  const { token } = theme.useToken();
  useEffect(() => {
    const login = () => {
      setAuthMode("login");
      authEditActions.setTrue();
    };
    const refreshDevices = () => {
      void mutate("/device/all", undefined, { revalidate: true });
    };
    const clearPrivateCache = () => {
      void mutate("/auth/info", undefined, { revalidate: true });
      void mutate("/device/all", undefined, { revalidate: true });
      deviceEditActions.setFalse();
    };
    window.addEventListener("wol-auth-required", login);
    window.addEventListener("wol-auth-changed", refreshDevices);
    window.addEventListener("wol-auth-cleared", clearPrivateCache);
    return () => {
      window.removeEventListener("wol-auth-required", login);
      window.removeEventListener("wol-auth-changed", refreshDevices);
      window.removeEventListener("wol-auth-cleared", clearPrivateCache);
    };
  }, [authEditActions, deviceEditActions, mutate]);
  const onThemeValueChange = useCallback(
    (checked: boolean) => setThemeValue(checked ? ITheme.Dark : ITheme.Light),
    [setThemeValue],
  );
  const logout = async () => {
    try {
      await fetcher.post("/auth/logout");
      clearAuthToken();
      await mutate("/auth/info", undefined, { revalidate: false });
      await mutate("/device/all", undefined, { revalidate: false });
      authChanged();
      message.success("已退出登录");
    } catch {
      message.error("退出登录失败，请重试");
    }
  };
  const userButton = (
    <div
      className={styles.button}
      role="button"
      tabIndex={0}
      aria-label={auth?.authenticated ? "管理员账户" : "管理员登录"}
      onClick={() => {
        if (!auth?.authenticated) {
          setAuthMode("login");
          authEditActions.setTrue();
        }
      }}
      onKeyDown={(e) => {
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault();
          e.currentTarget.click();
        }
      }}
    >
      <UserOutlined />
    </div>
  );
  return (
    <>
      <Layout.Header className={styles.header}>
        <div
          className={styles.container}
          style={{ color: token.colorTextLightSolid }}
        >
          <div className={styles.logo}>Wol</div>
          <div className={styles.buttons}>
            <Switch
              checked={themeValue === ITheme.Dark}
              checkedChildren={<MoonOutlined />}
              unCheckedChildren={<SunOutlined />}
              onChange={onThemeValueChange}
            />
            <div
              className={styles.button}
              role="button"
              tabIndex={0}
              aria-label="添加设备"
              onClick={() => {
                if (requireAuth()) deviceEditActions.setTrue();
              }}
              onKeyDown={(e) => {
                if (e.key === "Enter" || e.key === " ") {
                  e.preventDefault();
                  e.currentTarget.click();
                }
              }}
            >
              <PlusCircleOutlined />
            </div>
            {auth?.authenticated ? (
              <Dropdown
                trigger={["click"]}
                menu={{
                  items: [
                    {
                      key: "username",
                      label: auth.username || "管理员",
                      disabled: true,
                    },
                    {
                      key: "password",
                      label: "修改密码",
                      onClick: () => {
                        setAuthMode("password");
                        authEditActions.setTrue();
                      },
                    },
                    {
                      key: "logout",
                      label: "退出登录",
                      onClick: () => {
                        void logout();
                      },
                    },
                  ],
                }}
              >
                {userButton}
              </Dropdown>
            ) : (
              userButton
            )}
            <div
              className={styles.button}
              role="button"
              tabIndex={0}
              aria-label="GitHub 项目"
              onClick={() =>
                window.open(
                  "https://github.com/nashaofu/wol",
                  "_blank",
                  "noopener,noreferrer",
                )
              }
            >
              <GithubOutlined />
            </div>
          </div>
        </div>
      </Layout.Header>
      <AuthEdit
        open={authEditOpen}
        mode={authMode}
        onOk={authEditActions.setFalse}
        onCancel={authEditActions.setFalse}
      />
      <DeviceEdit
        open={deviceEditOpen}
        onOk={deviceEditActions.setFalse}
        onCancel={deviceEditActions.setFalse}
      />
    </>
  );
}
