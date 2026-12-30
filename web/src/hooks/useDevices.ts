import useSWR, { SWRConfiguration } from "swr";
import useSWRMutation, { SWRMutationConfiguration } from "swr/mutation";
import { nanoid } from "nanoid";
import fetcher from "@/utils/fetcher";
import { Device } from "@/types/device";
import { requestLogin } from "@/hooks/useAuth";

type DeviceMutation = Device[] | ((current: Device[]) => Device[]);
type UseSaveDevicesConfig = SWRMutationConfiguration<
  Device[],
  Error,
  "/device/save",
  DeviceMutation
>;

export function useDevices(config?: SWRConfiguration<Device[]>) {
  return useSWR<Device[]>(
    "/device/all",
    async (url) => {
      const resp = await fetcher.get<unknown, Omit<Device, "uid">[]>(url);
      const devices = resp.map((item) => ({
        ...item,
        power_configured: item.power_configured ?? Boolean(item.ssh),
        uid: nanoid(),
      }));

      return devices;
    },
    {
      revalidateOnFocus: false,
      ...config,
    },
  );
}

export function useSaveDevices(config?: UseSaveDevicesConfig) {
  const { mutate } = useDevices();
  return useSWRMutation(
    "/device/save",
    async (url, { arg }: { arg: DeviceMutation }) => {
      let next: Device[];
      if (typeof arg === "function") {
        const latest = await fetcher.get<unknown, Omit<Device, "uid">[]>(
          "/device/all",
        );
        if (
          latest.some((item) =>
            Object.prototype.hasOwnProperty.call(item, "power_configured"),
          )
        ) {
          requestLogin();
          throw new Error("请登录后重新执行保存操作");
        }
        next = arg(latest.map((item) => ({ ...item, uid: nanoid() })));
      } else {
        next = arg;
      }
      const resp = await fetcher.post<unknown, Omit<Device, "uid">[]>(
        url,
        next.map((item) => ({
          ...item,
          uid: undefined,
        })),
      );

      const devices: Device[] = resp.map((item) => ({
        ...item,
        power_configured: item.power_configured ?? Boolean(item.ssh),
        uid: nanoid(),
      }));

      await mutate(devices);

      return devices;
    },
    config,
  );
}

export function useAddDevice(config?: UseSaveDevicesConfig) {
  const saveDevices = useSaveDevices(config);

  return {
    ...saveDevices,
    trigger: (device: Omit<Device, "uid">) => {
      return saveDevices.trigger((current) => [
        ...current,
        {
          ...device,
          uid: nanoid(),
        },
      ]);
    },
  };
}

export function useUpdateDevice(config?: UseSaveDevicesConfig) {
  const { data: devices = [] } = useDevices();
  const saveDevices = useSaveDevices(config);

  return {
    ...saveDevices,
    trigger: (device: Device) => {
      const original = devices.find((item) => item.uid === device.uid);
      return saveDevices.trigger((current) => {
        if (
          !original ||
          !current.some(
            (item) => item.mac.toUpperCase() === original.mac.toUpperCase(),
          )
        )
          throw new Error("设备配置已变化，请刷新后重试");
        return current.map((item) =>
          item.mac.toUpperCase() === original.mac.toUpperCase() ? device : item,
        );
      });
    },
  };
}

export function useDeleteDevice(config?: UseSaveDevicesConfig) {
  const saveDevices = useSaveDevices(config);

  return {
    ...saveDevices,
    trigger: (device: Device) =>
      saveDevices.trigger((current) =>
        current.filter(
          (item) => item.mac.toUpperCase() !== device.mac.toUpperCase(),
        ),
      ),
  };
}

export function useWakeDevice(
  config?: SWRMutationConfiguration<void, Error, "/device/wake", Device>,
) {
  return useSWRMutation(
    "/device/wake",
    async (url, { arg }: { arg: Device }) => {
      await fetcher.post(url, { mac: arg.mac });
    },
    config,
  );
}
