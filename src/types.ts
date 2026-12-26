export type ProviderKind = "openai" | "anthropic" | "google" | "azure" | "aws" | "openrouter" | "deepseek" | "ollama" | "compatible";

export interface Provider {
  id: string;
  name: string;
  kind: ProviderKind;
  baseUrl: string;
  defaultModel: string;
  prefix: string;
  isDefault: boolean;
  hasSecret: boolean;
  credentialState?: "available" | "missing" | "inaccessible";
}

export interface CredentialStorageStatus {
  backend: "osKeyring" | "localVault";
  state: "unknown" | "available" | "locked" | "unavailable" | "accessDenied" | "error";
  readVerified: boolean;
  writeVerified: boolean;
  checkedAt: string | null;
  detail: string | null;
  vaultExists: boolean;
}

export interface ProviderStatus {
  providerId: string;
  state: "checking" | "passed" | "failed";
  checkedAt: string | null;
  httpStatus: number | null;
  detail: string | null;
}

export interface ProviderUsage {
  providerId: string;
  totalTokens: number;
  monthTokens: number;
  periodStart: string;
  periodEnd: string;
}

export interface TokenSummary {
  requests: number;
  tokensIn: number;
  tokensOut: number;
  totalTokens: number;
  averageTokens: number;
  averageTokensPerSecond: number;
}

export interface TokenBucket extends TokenSummary {
  date: string;
}

export interface ProviderStats {
  providerId: string;
  providerName: string;
  billingStartDay: number;
  periodStart: string;
  periodEnd: string;
  current: TokenSummary;
  historical: TokenSummary;
  daily: TokenBucket[];
  monthly: TokenBucket[];
}

export interface ApplicationProviderStats extends TokenSummary {
  providerId: string | null;
  providerName: string;
}

export interface ApplicationStats {
  applicationId: string;
  applicationName: string;
  historical: TokenSummary;
  providers: ApplicationProviderStats[];
  daily: TokenBucket[];
  monthly: TokenBucket[];
}

export type ModelAccess = "defaultOnly" | "selected" | "all";

export interface Application {
  id: string;
  name: string;
  port: number;
  apiKey: string;
  providerId: string | null;
  enabled: boolean;
  modelAccess: ModelAccess;
  allowedModels: string[];
  providers: ApplicationProvider[];
}

export interface ApplicationProvider {
  providerId: string;
  modelAccess: ModelAccess;
  allowedModels: string[];
}

export interface DashboardStats {
  requests: number;
  successRate: number;
  tokensIn: number;
  tokensOut: number;
  averageDurationMs: number;
  p95DurationMs: number;
  providerTokens: Array<{ provider: string; tokensIn: number; tokensOut: number; averageTokensPerSecond: number }>;
  daily: Array<{ day: string; requests: number }>;
  recent: RequestStat[];
}

export interface RequestStat {
  id: number;
  application: string;
  provider: string;
  model: string;
  publicModel: string;
  endpoint: string;
  modality: string;
  status: number;
  tokensIn: number;
  tokensOut: number;
  accumulatedTokensIn: number;
  accumulatedTokensOut: number;
  durationMs: number;
  requestBytes: number;
  responseBytes: number;
  errorType: string | null;
  createdAt: string;
}

export interface SettingsValues {
  portStart: number;
  portEnd: number;
  requestTimeoutSeconds: number;
  logConversations: boolean;
  autoCheckAvailability: boolean;
  conversationLogDirectory: string | null;
  conversationRetentionDays: number;
  conversationMaxFileMb: number;
  requestMetadataDays: number;
}

export interface Settings {
  configPath: string;
  profileId: string;
  savedDataDirectory: string;
  defaultConversationLogPath: string;
  statisticsDirectory: string;
  saved: SettingsValues;
  active: SettingsValues;
  revision: string;
}
