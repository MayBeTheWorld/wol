export interface Auth {
  configured: boolean;
  authenticated: boolean;
  username: string | null;
  csrf_token: string | null;
  expires_at: number | null;
}
