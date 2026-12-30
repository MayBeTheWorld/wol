export interface Device {
  uid: string;
  name: string;
  mac: string;
  ip: string;
  netmask: string;
  port: number;
  detection_ports?: number[];
  power_configured?: boolean;
  ssh?: {
    username: string;
    port: number;
    identity_file: string;
    known_hosts_file: string;
  } | null;
}

export enum DeviceStatus {
  Online = "Online",
  Offline = "Offline",
}

export interface DetectionResult {
  state: "Online" | "Offline" | "Mismatch" | "Unknown" | "Error";
  detail: string;
  actual_mac: string | null;
  identity_verified: boolean;
  detected_ip?: string;
}
