export interface Device {
  uid: string;
  name: string;
  mac: string;
  ip: string;
  netmask: string;
  port: number;
  detection_ports?: number[];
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
