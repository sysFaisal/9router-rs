<!-- ponytail: port visual 1:1 dari 9router profile/page.js. Settings dibaca GET /api/settings nyata (kosong sampai fetch selesai); requireLogin=POST /api/settings/require-login (rollback bila gagal), proxy/observability/sticky=PATCH /api/settings, password=PATCH /api/settings (backend branch bcrypt cost 10; error server ditampilkan apa adanya, tanpa sukses palsu), save OIDC/SAML=PATCH /api/settings, test OIDC=PATCH /api/settings lalu POST /api/auth/oidc/test, test SAML=POST /api/auth/saml/test, export/import database=GET/POST /api/settings/database, shutdown=POST /api/version/shutdown, logout=POST /api/auth/logout, test proxy=POST /api/settings/proxy-test. oidcClientSecret/samlCert hanya dikirim ke route lokal, tidak di-log. LanguageSwitcher shared dipakai untuk modal bahasa (controlled); tombol pemicu full-width lokal dipertahankan karena trigger pill shared tampil berbeda. Upload IdP metadata/cert membaca file lokal via FileReader seperti asal. -->
<script setup>
import { computed, onMounted, ref } from "vue";
import Card from "@/shared/components/Card.vue";
import Button from "@/shared/components/Button.vue";
import Toggle from "@/shared/components/Toggle.vue";
import Input from "@/shared/components/Input.vue";
import Modal from "@/shared/components/Modal.vue";
import ConfirmModal from "@/shared/components/ConfirmModal.vue";
import LanguageSwitcher from "@/shared/components/LanguageSwitcher.vue";
import { useTheme } from "@/shared/hooks/useTheme.js";
import { cn } from "@/shared/utils/cn.js";
import { getPreferredLocale } from "@/i18n/preference.js";

const { theme, setTheme } = useTheme();

const LOCALE_FLAGS = {
  en: "🇺🇸", vi: "🇻🇳", "zh-CN": "🇨🇳", "zh-TW": "🇹🇼", ja: "🇯🇵", "pt-BR": "🇧🇷", "pt-PT": "🇵🇹", ko: "🇰🇷", es: "🇪🇸", de: "🇩🇪", fr: "🇫🇷", he: "🇮🇱", ar: "🇸🇦", ru: "🇷🇺", pl: "🇵🇱", cs: "🇨🇿", nl: "🇳🇱", tr: "🇹🇷", uk: "🇺🇦", tl: "🇵🇭", id: "🇮🇩", th: "🇹🇭", km: "🇰🇭", hi: "🇮🇳", bn: "🇧🇩", ur: "🇵🇰", ro: "🇷🇴", sv: "🇸🇪", it: "🇮🇹", el: "🇬🇷", hu: "🇭🇺", fi: "🇫🇮", da: "🇩🇰", no: "🇳🇴", fa: "🇮🇷",
};
const LOCALE_NAMES = { "en": "English","vi": "Tiếng Việt","zh-CN": "简体中文","zh-TW": "繁體中文","ja": "日本語","pt-BR": "Português (Brasil)","pt-PT": "Português (Portugal)","ko": "한국어","es": "Español","de": "Deutsch","fr": "Français","he": "עברית","ar": "العربية","ru": "Русский","pl": "Polski","cs": "Čeština","nl": "Nederlands","tr": "Türkçe","uk": "Українська","tl": "Tagalog","id": "Indonesia","th": "ไทย","km": "ខ្មែរ","hi": "हिन्दी","bn": "বাংলা","ur": "اردو","ro": "Română","sv": "Svenska","it": "Italiano","el": "Ελληνικά","hu": "Magyar","fi": "Suomi","da": "Dansk","no": "Norsk","fa": "فارسی" };
const localeOptions = Object.keys(LOCALE_FLAGS).map((code) => ({ code, flag: LOCALE_FLAGS[code], name: LOCALE_NAMES[code] || code }));

const locale = ref("en");
onMounted(() => { locale.value = getPreferredLocale(); document.documentElement.lang = locale.value; });
const langOpen = ref(false);
const shutdownOpen = ref(false);
const isShuttingDown = ref(false);

// ponytail: settings hanya dari GET /api/settings nyata; mulai dari nilai kosong jujur, error ditampilkan apa adanya.
const emptySettings = ref({
  fallbackStrategy: "",
  comboStrategy: "",
  stickyRoundRobinLimit: 0,
  comboStickyRoundRobinLimit: 0,
  requireLogin: false,
  hasPassword: false,
  enableObservability: false,
  authMode: "password",
  ssoType: "oidc",
  outboundProxyEnabled: false,
});
const settingsError = ref("");
const settings = emptySettings;
const loadingSettings = ref(true);
const loading = ref(false);
const passLoading = ref(false);
const passwords = ref({ current: "", new: "", confirm: "" });
const passStatus = ref({ type: "", message: "" });

const dbLoading = ref(false);
const dbStatus = ref({ type: "", message: "" });
const dbAuth = ref({ open: false, mode: "", password: "" });

const oidcForm = ref({
  authMode: "password",
  oidcIssuerUrl: "",
  oidcClientId: "",
  oidcScopes: "openid profile email",
  oidcLoginLabel: "Sign in with OIDC",
});
const oidcClientSecret = ref("");
const oidcStatus = ref({ type: "", message: "" });
const oidcTestStatus = ref({ type: "", message: "" });
const oidcExpanded = ref(false);
const oidcLoading = ref(false);
const oidcTestLoading = ref(false);

const origin = typeof window !== "undefined" ? window.location.origin : "";
const oidcRedirectUri = origin ? `${origin}/api/auth/oidc/callback` : "/api/auth/oidc/callback";
const samlAcsUrl = origin ? `${origin}/api/auth/saml/acs` : "/api/auth/saml/acs";
const samlMetadataUrl = origin ? `${origin}/api/auth/saml/metadata` : "/api/auth/saml/metadata";

const ssoTypeTab = ref("saml");
const samlForm = ref({
  samlEntryPoint: "",
  samlIssuer: "urn:9router:sp",
  samlCert: "",
  samlLoginLabel: "Sign in with SAML SSO",
  samlAttributeEmail: "email",
  samlAttributeName: "name",
});
const samlStatus = ref({ type: "", message: "" });
const samlTestStatus = ref({ type: "", message: "" });
const showSamlGuide = ref(false);
const samlLoading = ref(false);
const samlTestLoading = ref(false);
const idpMetadataFileRef = ref(null);
const certFileRef = ref(null);
const importFileRef = ref(null);

const proxyForm = ref({ outboundProxyEnabled: false, outboundProxyUrl: "", outboundNoProxy: "" });
const proxyStatus = ref({ type: "", message: "" });
const proxyLoading = ref(false);
const proxyTestLoading = ref(false);

const isRemoteHost = ref(typeof window !== "undefined" ? !["localhost", "127.0.0.1", "::1"].includes(window.location.hostname) : false);
const observabilityEnabled = computed(() => settings.value.enableObservability === true);
const APP_NAME = "9Router Proxy";
const APP_VERSION = "0.1.0";

async function saveOidcSettings(authMode = oidcForm.value.authMode || "password") {
  const issuerUrl = oidcForm.value.oidcIssuerUrl.trim();
  const clientId = oidcForm.value.oidcClientId.trim();
  const scopes = oidcForm.value.oidcScopes.trim();
  const loginLabel = oidcForm.value.oidcLoginLabel.trim();
  const secret = oidcClientSecret.value.trim();

  if (authMode !== "password" && (!issuerUrl || !clientId || !secret) && !settings.value.oidcConfigured) {
    oidcStatus.value = { type: "error", message: "Issuer URL, client ID, and client secret are required to enable OIDC." };
    return;
  }

  oidcLoading.value = true;
  oidcStatus.value = { type: "", message: "" };
  oidcTestStatus.value = { type: "", message: "" };

  try {
    const payload = {
      authMode,
      ssoType: "oidc",
      oidcIssuerUrl: issuerUrl,
      oidcClientId: clientId,
      oidcScopes: scopes || "openid profile email",
      oidcLoginLabel: loginLabel || "Sign in with OIDC",
    };
    if (secret) payload.oidcClientSecret = secret;

    const res = await fetch("/api/settings", {
      method: "PATCH",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    });
    const data = await res.json().catch(() => ({}));
    if (res.ok) {
      settings.value = { ...settings.value, ...data };
      oidcForm.value = {
        authMode: data?.authMode || authMode,
        oidcIssuerUrl: data?.oidcIssuerUrl || issuerUrl,
        oidcClientId: data?.oidcClientId || clientId,
        oidcScopes: data?.oidcScopes || scopes || "openid profile email",
        oidcLoginLabel: data?.oidcLoginLabel || loginLabel || "Sign in with OIDC",
      };
      oidcClientSecret.value = "";
      oidcStatus.value = {
        type: "success",
        message: authMode === "oidc" ? "OIDC login enabled" : authMode === "both" ? "Password and OIDC login enabled" : "OIDC settings saved",
      };
    } else {
      oidcStatus.value = { type: "error", message: data.error || "Failed to save OIDC settings" };
    }
  } catch {
    oidcStatus.value = { type: "error", message: "An error occurred" };
  } finally {
    oidcLoading.value = false;
  }
}

async function testOidcConnection() {
  const issuerUrl = oidcForm.value.oidcIssuerUrl.trim();
  const clientId = oidcForm.value.oidcClientId.trim();
  const scopes = oidcForm.value.oidcScopes.trim();
  const secret = oidcClientSecret.value.trim();

  if (!issuerUrl || !clientId) {
    oidcTestStatus.value = { type: "error", message: "Issuer URL and client ID are required to test the connection." };
    return;
  }

  oidcTestLoading.value = true;
  oidcStatus.value = { type: "", message: "" };
  oidcTestStatus.value = { type: "", message: "" };

  try {
    const saveRes = await fetch("/api/settings", {
      method: "PATCH",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        authMode: oidcForm.value.authMode || settings.value.authMode || "password",
        oidcIssuerUrl: issuerUrl,
        oidcClientId: clientId,
        oidcScopes: scopes || "openid profile email",
        oidcLoginLabel: oidcForm.value.oidcLoginLabel.trim() || "Sign in with OIDC",
        ...(secret ? { oidcClientSecret: secret } : {}),
      }),
    });
    const saved = await saveRes.json().catch(() => ({}));
    if (!saveRes.ok) {
      oidcTestStatus.value = { type: "error", message: saved.error || "Failed to save OIDC settings before testing" };
      return;
    }

    const res = await fetch("/api/auth/oidc/test", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        issuerUrl: saved.oidcIssuerUrl || issuerUrl,
        clientId: saved.oidcClientId || clientId,
        scopes: saved.oidcScopes || scopes || "openid profile email",
      }),
    });
    const data = await res.json().catch(() => ({}));
    if (res.ok && data?.ok) {
      const statusMessage = data.clientSecretTested
        ? data.clientSecretValid === true
          ? `Connection OK. Discovery loaded from ${data.issuerUrl}. Client secret validated too.`
          : `Connection OK. Discovery loaded from ${data.issuerUrl}. Client secret was not checked.`
        : `Connection OK. Discovery loaded from ${data.issuerUrl}.`;
      oidcTestStatus.value = { type: "success", message: statusMessage };
    } else {
      oidcTestStatus.value = { type: "error", message: data.error || "OIDC connection test failed" };
    }
  } catch {
    oidcTestStatus.value = { type: "error", message: "An error occurred" };
  } finally {
    oidcTestLoading.value = false;
  }
}

async function saveSamlSettings(targetAuthMode = oidcForm.value.authMode || "password") {
  samlLoading.value = true;
  samlStatus.value = { type: "", message: "" };
  samlTestStatus.value = { type: "", message: "" };

  try {
    const payload = {
      authMode: targetAuthMode,
      ssoType: "saml",
      samlEntryPoint: samlForm.value.samlEntryPoint.trim(),
      samlIssuer: samlForm.value.samlIssuer.trim() || "urn:9router:sp",
      samlCert: samlForm.value.samlCert.trim(),
      samlLoginLabel: samlForm.value.samlLoginLabel.trim() || "Sign in with SAML SSO",
      samlAttributeEmail: samlForm.value.samlAttributeEmail.trim() || "email",
      samlAttributeName: samlForm.value.samlAttributeName.trim() || "name",
    };

    const res = await fetch("/api/settings", {
      method: "PATCH",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    });
    const data = await res.json().catch(() => ({}));
    if (res.ok) {
      settings.value = { ...settings.value, ...data };
      samlForm.value = {
        samlEntryPoint: data?.samlEntryPoint || payload.samlEntryPoint,
        samlIssuer: data?.samlIssuer || payload.samlIssuer,
        samlCert: data?.samlCert || payload.samlCert,
        samlLoginLabel: data?.samlLoginLabel || payload.samlLoginLabel,
        samlAttributeEmail: data?.samlAttributeEmail || payload.samlAttributeEmail,
        samlAttributeName: data?.samlAttributeName || payload.samlAttributeName,
      };
      samlStatus.value = {
        type: "success",
        message:
          targetAuthMode === "sso" || targetAuthMode === "saml"
            ? "SAML SSO login enabled"
            : targetAuthMode === "both"
              ? "Password and SAML SSO login enabled"
              : "SAML 2.0 settings saved",
      };
    } else {
      samlStatus.value = { type: "error", message: data.error || "Failed to save SAML settings" };
    }
  } catch {
    samlStatus.value = { type: "error", message: "An error occurred while saving SAML settings" };
  } finally {
    samlLoading.value = false;
  }
}

async function testSamlConnection() {
  samlTestLoading.value = true;
  samlStatus.value = { type: "", message: "" };
  samlTestStatus.value = { type: "", message: "" };

  try {
    const res = await fetch("/api/auth/saml/test", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        samlEntryPoint: samlForm.value.samlEntryPoint.trim(),
        samlIssuer: samlForm.value.samlIssuer.trim(),
        samlCert: samlForm.value.samlCert.trim(),
      }),
    });
    const data = await res.json().catch(() => ({}));
    if (res.ok && data.ok) {
      samlTestStatus.value = { type: "success", message: data.message || "SAML configuration verified!" };
    } else {
      samlTestStatus.value = { type: "error", message: data.error || "SAML configuration test failed" };
    }
  } catch {
    samlTestStatus.value = { type: "error", message: "An error occurred while testing SAML configuration" };
  } finally {
    samlTestLoading.value = false;
  }
}

function apiErrorMessage(err, body, fallback) {
  if (body && typeof body.error === "string" && body.error.trim()) return body.error;
  return fallback;
}

let pendingImportFile = null;

// Settings nyata per field; gagal request -> error apa adanya. oidcClientSecret/samlCert tak pernah diisi ke DOM.
async function loadSettings() {
  loadingSettings.value = true;
  settingsError.value = "";
  try {
    const res = await fetch("/api/settings", { credentials: "same-origin" });
    const v = await res.json().catch(() => null);
    if (!res.ok) throw new Error(v?.error ? String(v.error) : `HTTP ${res.status}`);
    if (!v || typeof v !== "object" || Array.isArray(v)) throw new Error("Invalid settings response");
    if (typeof v.requireLogin === "boolean") settings.value.requireLogin = v.requireLogin;
    if (typeof v.hasPassword === "boolean") settings.value.hasPassword = v.hasPassword;
    if (typeof v.authMode === "string") { settings.value.authMode = v.authMode; oidcForm.value.authMode = v.authMode; }
    if (typeof v.ssoType === "string") settings.value.ssoType = v.ssoType;
    if (typeof v.fallbackStrategy === "string") settings.value.fallbackStrategy = v.fallbackStrategy;
    if (typeof v.comboStrategy === "string") settings.value.comboStrategy = v.comboStrategy;
    if (Number.isFinite(v.stickyRoundRobinLimit)) settings.value.stickyRoundRobinLimit = v.stickyRoundRobinLimit;
    if (Number.isFinite(v.comboStickyRoundRobinLimit)) settings.value.comboStickyRoundRobinLimit = v.comboStickyRoundRobinLimit;
    if (typeof v.enableObservability === "boolean") settings.value.enableObservability = v.enableObservability;
    if (typeof v.outboundProxyEnabled === "boolean") { settings.value.outboundProxyEnabled = v.outboundProxyEnabled; proxyForm.value.outboundProxyEnabled = v.outboundProxyEnabled; }
    if (typeof v.outboundProxyUrl === "string") proxyForm.value.outboundProxyUrl = v.outboundProxyUrl;
    if (typeof v.outboundNoProxy === "string") proxyForm.value.outboundNoProxy = v.outboundNoProxy;
    if (typeof v.samlEntryPoint === "string") samlForm.value.samlEntryPoint = v.samlEntryPoint;
    if (typeof v.samlLoginLabel === "string") samlForm.value.samlLoginLabel = v.samlLoginLabel;
    if (typeof v.samlAttributeEmail === "string") samlForm.value.samlAttributeEmail = v.samlAttributeEmail;
    if (typeof v.samlAttributeName === "string") samlForm.value.samlAttributeName = v.samlAttributeName;
    if (typeof v.oidcIssuerUrl === "string") oidcForm.value.oidcIssuerUrl = v.oidcIssuerUrl;
    if (typeof v.oidcClientId === "string") oidcForm.value.oidcClientId = v.oidcClientId;
    if (typeof v.oidcScopes === "string") oidcForm.value.oidcScopes = v.oidcScopes;
    if (typeof v.oidcLoginLabel === "string") oidcForm.value.oidcLoginLabel = v.oidcLoginLabel;
  } catch (e) {
    settingsError.value = e?.message || "Failed to load settings";
  } finally {
    loadingSettings.value = false;
  }
}
onMounted(loadSettings);

async function patchSettings(body) {
  const res = await fetch("/api/settings", {
    method: "PATCH",
    credentials: "same-origin",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  if (!res.ok) {
    const parsed = await res.json().catch(() => null);
    throw new Error(apiErrorMessage(null, parsed, "Permintaan gagal. Silakan coba lagi."));
  }
  return res;
}

async function onRequireLoginChange(value) {
  const old = settings.value.requireLogin === true;
  settings.value.requireLogin = value;
  try {
    const res = await fetch("/api/settings/require-login", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ requireLogin: value }),
    });
    if (!res.ok) throw new Error("gagal");
  } catch {
    settings.value.requireLogin = old;
  }
}

async function onObservabilityChange(value) {
  const old = settings.value.enableObservability === true;
  settings.value.enableObservability = value;
  try {
    await patchSettings({ enableObservability: value });
  } catch {
    settings.value.enableObservability = old;
  }
}

async function onProxyEnabledChange(value) {
  const old = settings.value.outboundProxyEnabled === true;
  settings.value.outboundProxyEnabled = value;
  proxyForm.value.outboundProxyEnabled = value;
  try {
    await patchSettings({ outboundProxyEnabled: value });
  } catch {
    settings.value.outboundProxyEnabled = old;
    proxyForm.value.outboundProxyEnabled = old;
  }
}

async function onFallbackStrategyChange(value) {
  settings.value.fallbackStrategy = value ? "round-robin" : "fill-first";
  if (value) {
    const n = Number.parseInt(String(settings.value.stickyRoundRobinLimit), 10);
    if (Number.isInteger(n) && n > 0) {
      try { await patchSettings({ stickyRoundRobinLimit: n }); } catch { /* abaikan mengikuti Leptos */ }
    }
  }
}

async function onComboStrategyChange(value) {
  settings.value.comboStrategy = value ? "round-robin" : "fallback";
  if (value) {
    const n = Number.parseInt(String(settings.value.comboStickyRoundRobinLimit), 10);
    if (Number.isInteger(n) && n > 0) {
      try { await patchSettings({ comboStickyRoundRobinLimit: n }); } catch { /* abaikan mengikuti Leptos */ }
    }
  }
}

async function onPasswordSubmit(event) {
  event.preventDefault();
  if (passwords.value.new !== passwords.value.confirm) {
    passStatus.value = { type: "error", message: "Passwords do not match" };
    return;
  }
  passStatus.value = { type: "", message: "" };
  passLoading.value = true;
  try {
    await patchSettings({ currentPassword: passwords.value.current, newPassword: passwords.value.new });
    passStatus.value = { type: "success", message: "Password updated" };
    passwords.value = { current: "", new: "", confirm: "" };
  } catch (err) {
    passStatus.value = { type: "error", message: err.message || "Permintaan gagal. Silakan coba lagi." };
  } finally {
    passLoading.value = false;
  }
}

async function onProxySubmit(event) {
  event.preventDefault();
  if (settings.value.outboundProxyEnabled !== true) return;
  proxyStatus.value = { type: "", message: "" };
  proxyLoading.value = true;
  try {
    await patchSettings({
      outboundProxyEnabled: proxyForm.value.outboundProxyEnabled === true,
      outboundProxyUrl: proxyForm.value.outboundProxyUrl,
      outboundNoProxy: proxyForm.value.outboundNoProxy,
    });
    proxyStatus.value = { type: "success", message: "Proxy settings applied" };
  } catch (err) {
    proxyStatus.value = { type: "error", message: err.message || "Permintaan gagal. Silakan coba lagi." };
  } finally {
    proxyLoading.value = false;
  }
}

async function onProxyTest() {
  if (proxyTestLoading.value) return;
  proxyStatus.value = { type: "", message: "" };
  proxyTestLoading.value = true;
  try {
    const res = await fetch("/api/settings/proxy-test", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ proxyUrl: proxyForm.value.outboundProxyUrl || undefined }),
    });
    const data = await res.json().catch(() => null);
    if (!res.ok || data?.ok === false) throw new Error(apiErrorMessage(null, data, "Proxy test failed"));
    proxyStatus.value = { type: "success", message: `Proxy OK (${data?.elapsedMs ?? "?"} ms)` };
  } catch (err) {
    proxyStatus.value = { type: "error", message: err.message || "Proxy test failed" };
  } finally {
    proxyTestLoading.value = false;
  }
}
function updateOidcForm(field, value) {
  oidcForm.value = { ...oidcForm.value, [field]: value };
}
function updateSamlForm(field, value) {
  samlForm.value = { ...samlForm.value, [field]: value };
}

function handleIdpMetadataUpload(event) {
  const file = event.target.files?.[0];
  if (idpMetadataFileRef.value) idpMetadataFileRef.value.value = "";
  if (!file) return;
  const reader = new FileReader();
  reader.onload = (e) => {
    try {
      const xmlText = e.target?.result || "";
      const parser = new DOMParser();
      const doc = parser.parseFromString(xmlText, "text/xml");
      const parserError = doc.querySelector("parsererror");
      if (parserError) {
        samlStatus.value = { type: "error", message: "Unable to parse valid SAML IdP metadata from XML file" };
        return;
      }
      const entityID = doc.documentElement.getAttribute("entityID") || "";
      const ssoNodes = Array.from(doc.querySelectorAll("SingleSignOnService, *|SingleSignOnService"));
      let ssoUrl = "";
      for (const node of ssoNodes) {
        const binding = node.getAttribute("Binding") || "";
        const location = node.getAttribute("Location") || "";
        if (location) {
          ssoUrl = location;
          if (binding.includes("HTTP-Redirect")) break;
        }
      }
      const certNodes = Array.from(doc.querySelectorAll("X509Certificate, *|X509Certificate"));
      let certStr = "";
      if (certNodes.length > 0) certStr = certNodes[0].textContent.trim();
      samlForm.value = {
        ...samlForm.value,
        samlEntryPoint: ssoUrl || samlForm.value.samlEntryPoint,
        samlIssuer: samlForm.value.samlIssuer || "urn:9router:sp",
        samlCert: certStr || samlForm.value.samlCert,
      };
      samlStatus.value = {
        type: "success",
        message: `IdP Metadata imported! (SSO URL: ${ssoUrl ? "found" : "not found"}, EntityID: ${entityID ? "found" : "not found"}, Cert: ${certStr ? "found" : "not found"})`,
      };
    } catch {
      samlStatus.value = { type: "error", message: "Error reading IdP Metadata XML file" };
    }
  };
  reader.readAsText(file);
}

function handleCertFileUpload(event) {
  const file = event.target.files?.[0];
  if (certFileRef.value) certFileRef.value.value = "";
  if (!file) return;
  const reader = new FileReader();
  reader.onload = (e) => {
    const text = e.target?.result || "";
    samlForm.value = { ...samlForm.value, samlCert: text.trim() };
    samlStatus.value = { type: "success", message: "Certificate file loaded into configuration." };
  };
  reader.readAsText(file);
}

function handleImportDatabaseFile(event) {
  const file = event.target.files?.[0];
  if (importFileRef.value) importFileRef.value.value = "";
  if (!file) return;
  pendingImportFile = file;
  dbStatus.value = { type: "", message: "" };
  dbAuth.value = { open: true, mode: "import", password: "" };
}

// Password hanya dikirim sebagai header/body ke endpoint database; tidak disimpan/ditampilkan.
async function handleExportDatabase(password) {
  dbLoading.value = true;
  dbStatus.value = { type: "", message: "" };
  try {
    const res = await fetch("/api/settings/database", {
      credentials: "same-origin",
      headers: { "x-9r-password": password },
    });
    const payload = await res.json().catch(() => ({}));
    if (!res.ok) throw new Error(apiErrorMessage(null, payload, "Failed to export database"));
    const blob = new Blob([JSON.stringify(payload, null, 2)], { type: "application/json" });
    const url = URL.createObjectURL(blob);
    const anchor = document.createElement("a");
    const stamp = new Date().toISOString().replace(/[.:]/g, "-");
    anchor.href = url;
    anchor.download = `9router-backup-${stamp}.json`;
    document.body.appendChild(anchor);
    anchor.click();
    document.body.removeChild(anchor);
    URL.revokeObjectURL(url);
    dbStatus.value = { type: "success", message: "Database backup downloaded" };
  } catch (err) {
    dbStatus.value = { type: "error", message: err.message || "Failed to export database" };
  } finally {
    dbLoading.value = false;
  }
}

async function runImportDatabase(password) {
  const file = pendingImportFile;
  if (!file) return;
  dbLoading.value = true;
  try {
    const payload = JSON.parse(await file.text());
    const res = await fetch("/api/settings/database", {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ ...payload, password }),
    });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) throw new Error(apiErrorMessage(null, data, "Failed to import database"));
    await loadSettings();
    dbStatus.value = { type: "success", message: "Database imported successfully" };
  } catch (err) {
    dbStatus.value = { type: "error", message: err.message || "Invalid backup file" };
  } finally {
    pendingImportFile = null;
    dbLoading.value = false;
  }
}

async function handleDbAuthConfirm() {
  const { mode, password } = dbAuth.value;
  dbAuth.value = { open: false, mode: "", password: "" };
  if (mode === "export") await handleExportDatabase(password);
  else if (mode === "import") await runImportDatabase(password);
}

async function handleShutdown() {
  isShuttingDown.value = true;
  try {
    await fetch("/api/version/shutdown", { method: "POST", credentials: "same-origin" });
  } catch {
    // ponytail: kegagalan wajar saat server mati; abaikan mengikuti asal.
  } finally {
    isShuttingDown.value = false;
    shutdownOpen.value = false;
  }
}

async function handleLogout() {
  try {
    const res = await fetch("/api/auth/logout", { method: "POST", credentials: "same-origin" });
    if (res.ok) window.location.assign("/login");
  } catch {
    // ponytail: diam mengikuti asal.
  }
}

function copyText(text, statusRef, message) {
  if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
    navigator.clipboard.writeText(text).catch(() => {});
  }
  statusRef.value = { type: "success", message };
}

function pickLocale(code) {
  locale.value = code;
  document.documentElement.lang = code;
  langOpen.value = false;
  // ponytail: ganti bahasa hanya state lokal slice statis; i18n runtime belum terport.
}
function onLangClose(code) {
  if (code) pickLocale(code);
  else langOpen.value = false;
}
</script>

<template>
  <p v-if="loadingSettings" class="text-sm text-text-muted">Loading settings...</p>
  <p v-else-if="settingsError" role="alert" class="rounded-lg border border-red-500/30 bg-red-500/5 px-3 py-2 text-sm text-red-500">{{ settingsError }}</p>
  <div class="max-w-2xl mx-auto px-4 sm:px-0">
    <div class="flex flex-col gap-6">
      <!-- Local Mode Info -->
      <Card>
        <div class="flex flex-col sm:flex-row sm:items-center sm:justify-between gap-4 mb-4">
          <div class="flex items-center gap-3 sm:gap-4">
            <div class="size-10 sm:size-12 rounded-lg bg-green-500/10 text-green-500 flex items-center justify-center shrink-0">
              <span class="material-symbols-outlined text-xl sm:text-2xl">computer</span>
            </div>
            <div>
              <h2 class="text-lg sm:text-xl font-semibold">Local Mode</h2>
              <p class="text-sm text-text-muted">Running on your machine</p>
            </div>
          </div>
          <div class="inline-flex p-1 rounded-full lg-inset w-full sm:w-auto">
            <button
              v-for="option in ['light', 'dark', 'system']"
              :key="option"
              type="button"
              :aria-pressed="theme === option"
              :class="cn(
                'flex items-center justify-center gap-1 sm:gap-1.5 px-2 sm:px-3 py-1.5 rounded-full font-medium transition-all flex-1 sm:flex-initial',
                theme === option ? 'bg-[#e56a4a] text-white shadow-sm' : 'text-text-muted hover:text-text-main',
              )"
              @click="setTheme(option)"
            >
              <span class="material-symbols-outlined text-[18px]">{{ option === 'light' ? 'light_mode' : option === 'dark' ? 'dark_mode' : 'contrast' }}</span>
              <span class="capitalize text-xs sm:text-sm">{{ option }}</span>
            </button>
          </div>
        </div>
        <div class="flex flex-col gap-3 pt-4 border-t border-border">
          <div class="flex flex-col sm:flex-row sm:items-center sm:justify-between p-3 rounded-lg bg-bg border border-border gap-2">
            <div>
              <p class="font-medium text-sm sm:text-base">Database Location</p>
              <p class="text-xs sm:text-sm text-text-muted font-mono break-all">~/.9router/db/data.sqlite</p>
            </div>
          </div>
          <div class="flex flex-col sm:flex-row gap-2">
            <Button variant="secondary" icon="download" :loading="dbLoading" class-name="w-full sm:w-auto" @click="dbAuth = { open: true, mode: 'export', password: '' }">Download Backup</Button>
            <Button variant="outline" icon="upload" :disabled="dbLoading" class-name="w-full sm:w-auto" @click="importFileRef?.click()">Import Backup</Button>
            <input ref="importFileRef" type="file" accept="application/json,.json" class="hidden" @change="handleImportDatabaseFile" />
          </div>
          <p v-if="dbStatus.message" :class="`text-sm ${dbStatus.type === 'error' ? 'text-red-500' : 'text-green-600 dark:text-green-400'}`">{{ dbStatus.message }}</p>
        </div>
      </Card>

      <!-- Language -->
      <Card>
        <div class="flex items-center gap-3 mb-4">
          <div class="size-10 rounded-lg bg-blue-500/10 text-blue-500 flex items-center justify-center shrink-0">
            <span class="material-symbols-outlined text-[20px]">language</span>
          </div>
          <h3 class="text-base sm:text-lg font-semibold">Language</h3>
        </div>
        <!-- ponytail: LanguageSwitcher shared belum dipakai untuk trigger — trigger pill shared (ikon+nama+flag) berbeda dari tombol full-width profile; modal memakai LanguageSwitcher shared tercontrolled. -->
        <button type="button" data-i18n-skip="true" class="flex items-center justify-between w-full p-3 rounded-lg bg-bg border border-border hover:border-brand-500/50 transition-colors" @click="langOpen = true">
          <span class="text-sm text-text-muted">Display language</span>
          <span class="text-2xl">{{ LOCALE_FLAGS[locale] || '🌐' }}</span>
        </button>
      </Card>

      <!-- Security -->
      <Card>
        <div class="flex items-center gap-3 mb-4">
          <div class="p-2 rounded-lg bg-brand-500/10 text-primary shrink-0">
            <span class="material-symbols-outlined text-[20px]">shield</span>
          </div>
          <h3 class="text-base sm:text-lg font-semibold">Security</h3>
        </div>
        <div class="flex flex-col gap-4">
          <div class="flex items-start sm:items-center justify-between gap-4">
            <div class="flex-1 min-w-0">
              <p class="font-medium text-sm sm:text-base">Require login</p>
              <p class="text-xs sm:text-sm text-text-muted">When ON, dashboard requires password. When OFF, access without login.</p>
            </div>
            <Toggle :checked="settings.requireLogin === true" :disabled="loading" @change="onRequireLoginChange($event)" />
          </div>
          <form v-if="settings.requireLogin === true" class="flex flex-col gap-4 pt-4 border-t border-border/50" @submit="onPasswordSubmit">
            <div v-if="settings.hasPassword" class="flex flex-col gap-2">
              <label class="text-xs sm:text-sm font-medium">Current Password</label>
              <Input v-model="passwords.current" type="password" placeholder="Enter current password" required />
            </div>
            <div class="grid grid-cols-1 sm:grid-cols-2 gap-4">
              <div class="flex flex-col gap-2">
                <label class="text-xs sm:text-sm font-medium">New Password</label>
                <Input v-model="passwords.new" type="password" placeholder="Enter new password" required />
              </div>
              <div class="flex flex-col gap-2">
                <label class="text-xs sm:text-sm font-medium">Confirm New Password</label>
                <Input v-model="passwords.confirm" type="password" placeholder="Confirm new password" required />
              </div>
            </div>
            <p v-if="passStatus.message" :class="`text-xs sm:text-sm ${passStatus.type === 'error' ? 'text-red-500' : 'text-green-500'}`">{{ passStatus.message }}</p>
            <div class="pt-2">
              <Button type="submit" variant="primary" :loading="passLoading" class-name="w-full sm:w-auto">{{ settings.hasPassword ? 'Update Password' : 'Set Password' }}</Button>
            </div>
          </form>
        </div>
      </Card>

      <!-- Single Sign-On (SSO) -->
      <Card>
        <button type="button" class="w-full flex items-center gap-3 text-left" @click="oidcExpanded = !oidcExpanded">
          <div class="p-2 rounded-lg bg-indigo-500/10 text-indigo-500 shrink-0">
            <span class="material-symbols-outlined text-[20px]">lock_open</span>
          </div>
          <div class="flex-1 min-w-0">
            <h3 class="text-base sm:text-lg font-semibold">Single Sign-On (SSO)</h3>
            <p class="text-xs text-text-muted">
              {{ settings.authMode === 'sso' || settings.authMode === 'oidc' || settings.authMode === 'saml' ? `${settings.ssoType === 'saml' ? 'SAML 2.0' : 'OIDC'} SSO active` : settings.authMode === 'both' ? `Password + ${settings.ssoType === 'saml' ? 'SAML 2.0' : 'OIDC'} active` : 'Optional SSO via Okta, Entra ID, Keycloak, or OIDC' }}
            </p>
          </div>
          <span class="material-symbols-outlined text-text-muted shrink-0">{{ oidcExpanded ? 'expand_less' : 'expand_more' }}</span>
        </button>

        <div v-if="oidcExpanded" class="flex flex-col gap-4 mt-4">
          <p class="text-xs sm:text-sm text-text-muted">Configure enterprise Single Sign-On (SSO) for dashboard access using SAML 2.0 or OIDC.</p>

          <div class="flex flex-col gap-2">
            <label class="font-medium text-sm sm:text-base">SSO Protocol</label>
            <div class="flex p-1 rounded-full lg-inset">
              <button
                v-for="tab in [{ value: 'saml', label: 'SAML 2.0' }, { value: 'oidc', label: 'OIDC' }]"
                :key="tab.value"
                type="button"
                :aria-pressed="ssoTypeTab === tab.value"
                :class="cn(
                  'flex-1 py-1.5 px-3 rounded-full font-medium text-xs sm:text-sm transition-all text-center',
                  ssoTypeTab === tab.value ? 'bg-[#e56a4a] text-white shadow-sm' : 'text-text-muted hover:text-text-main',
                )"
                @click="ssoTypeTab = tab.value"
              >{{ tab.label }}</button>
            </div>
          </div>

          <div class="flex flex-col gap-2">
            <label class="font-medium text-sm sm:text-base">Auth Mode</label>
            <div class="grid grid-cols-1 sm:grid-cols-3 gap-2">
              <button
                v-for="option in [
                  { value: 'password', title: 'Password only', desc: 'Keep legacy password login.' },
                  { value: 'sso', title: `${ssoTypeTab === 'saml' ? 'SAML' : 'OIDC'} only`, desc: 'Require SSO for dashboard access.' },
                  { value: 'both', title: 'Both', desc: 'Allow password or SSO login.' },
                ]"
                :key="option.value"
                type="button"
                :class="cn(
                  'text-left rounded-lg border p-3 transition-colors',
                  (option.value === 'password' ? oidcForm.authMode === 'password' : option.value === 'sso' ? (oidcForm.authMode === 'sso' || oidcForm.authMode === 'saml' || oidcForm.authMode === 'oidc') : oidcForm.authMode === 'both')
                    ? 'border-brand-500 bg-brand-500/5'
                    : 'border-border bg-bg hover:bg-black/5 dark:hover:bg-white/5',
                )"
                :disabled="loading || oidcLoading || samlLoading"
                @click="updateOidcForm('authMode', option.value)"
              >
                <p class="font-medium text-sm sm:text-base">{{ option.title }}</p>
                <p class="text-xs sm:text-sm text-text-muted mt-1">{{ option.desc }}</p>
              </button>
            </div>
          </div>

          <!-- SAML Panel -->
          <div v-if="ssoTypeTab === 'saml'" class="flex flex-col gap-4 pt-2 border-t border-border/50">
            <div class="rounded-lg border border-border bg-bg/80 overflow-hidden">
              <button type="button" class="w-full p-3 flex items-center justify-between gap-2 text-left hover:bg-surface/50 transition-colors" @click="showSamlGuide = !showSamlGuide">
                <div class="flex items-center gap-2">
                  <span class="material-symbols-outlined text-primary text-lg">menu_book</span>
                  <div>
                    <p class="font-semibold text-xs sm:text-sm text-text-main">IdP Setup Guidelines &amp; Provider Configuration Instructions</p>
                    <p class="text-[11px] text-text-muted">Click to view setup steps for AWS IAM Identity Center, Okta, Entra ID, Keycloak, &amp; Authentik</p>
                  </div>
                </div>
                <span class="material-symbols-outlined text-text-muted transition-transform text-lg" :style="{ transform: showSamlGuide ? 'rotate(180deg)' : 'none' }">expand_more</span>
              </button>
              <div v-if="showSamlGuide" class="p-4 border-t border-border bg-surface/30 text-xs text-text-main flex flex-col gap-3">
                <div class="p-2.5 rounded border border-brand-500/20 bg-brand-500/5 text-primary text-xs">
                  <p class="font-semibold mb-1">🔑 Required Service Provider (SP) Values for your IdP Setup:</p>
                  <ul class="list-disc pl-4 space-y-1 font-mono text-[11px]">
                    <li><b>Assertion Consumer Service (ACS) URL:</b> <code class="bg-bg px-1 py-0.5 rounded break-all">{{ samlAcsUrl }}</code></li>
                    <li><b>SP Entity ID / Audience URI:</b> <code class="bg-bg px-1 py-0.5 rounded break-all">{{ samlForm.samlIssuer || 'urn:9router:sp' }}</code></li>
                    <li><b>NameID Format:</b> <code class="bg-bg px-1 py-0.5 rounded">EmailAddress</code> or <code class="bg-bg px-1 py-0.5 rounded">Unspecified</code></li>
                  </ul>
                </div>
                <div class="grid grid-cols-1 md:grid-cols-2 gap-3 pt-1">
                  <div class="p-3 rounded border border-border bg-bg/50 flex flex-col gap-1.5">
                    <p class="font-semibold text-text-main flex items-center gap-1.5"><span>☁️</span> AWS IAM Identity Center</p>
                    <ol class="list-decimal pl-4 text-text-muted space-y-1">
                      <li>Applications → <b>Add application</b> → Select <b>Add custom SAML 2.0 application</b>.</li>
                      <li>Set <b>Application ACS URL</b> to <code class="text-text-main font-mono">{{ samlAcsUrl }}</code>.</li>
                      <li>Set <b>Application SAML audience</b> to <code class="text-text-main font-mono">{{ samlForm.samlIssuer || 'urn:9router:sp' }}</code>.</li>
                      <li>Under <i>Attribute mappings</i>, map <code class="text-text-main font-mono">Subject</code> or <code class="text-text-main font-mono">email</code> to <code class="text-text-main font-mono">${'{user:email}'}</code>.</li>
                      <li>Download <b>IAM Identity Center SAML metadata XML</b> file and use 1-Click Import below!</li>
                    </ol>
                  </div>
                  <div class="p-3 rounded border border-border bg-bg/50 flex flex-col gap-1.5">
                    <p class="font-semibold text-text-main flex items-center gap-1.5"><span>🔷</span> Microsoft Entra ID (Azure AD)</p>
                    <ol class="list-decimal pl-4 text-text-muted space-y-1">
                      <li>Enterprise Applications → <b>New application</b> → <b>Create your own application</b>.</li>
                      <li>Select <b>Single sign-on</b> → <b>SAML</b>.</li>
                      <li><b>Identifier (Entity ID):</b> <code class="text-text-main font-mono">{{ samlForm.samlIssuer || 'urn:9router:sp' }}</code></li>
                      <li><b>Reply URL (ACS):</b> <code class="text-text-main font-mono">{{ samlAcsUrl }}</code></li>
                      <li>Download <b>Federation Metadata XML</b> and import or copy X.509 Certificate.</li>
                    </ol>
                  </div>
                  <div class="p-3 rounded border border-border bg-bg/50 flex flex-col gap-1.5">
                    <p class="font-semibold text-text-main flex items-center gap-1.5"><span>🟢</span> Okta / Auth0</p>
                    <ol class="list-decimal pl-4 text-text-muted space-y-1">
                      <li>Applications → <b>Create App Integration</b> → Select <b>SAML 2.0</b>.</li>
                      <li><b>Single Sign-On URL:</b> <code class="text-text-main font-mono">{{ samlAcsUrl }}</code></li>
                      <li><b>Audience URI (SP Entity ID):</b> <code class="text-text-main font-mono">{{ samlForm.samlIssuer || 'urn:9router:sp' }}</code></li>
                      <li>Name ID format: <i>EmailAddress</i>.</li>
                      <li>Download Identity Provider metadata XML or copy the X.509 cert.</li>
                    </ol>
                  </div>
                  <div class="p-3 rounded border border-border bg-bg/50 flex flex-col gap-1.5">
                    <p class="font-semibold text-text-main flex items-center gap-1.5"><span>🛡️</span> Keycloak / Authentik</p>
                    <ol class="list-decimal pl-4 text-text-muted space-y-1">
                      <li>Clients → <b>Create client</b> → Select <b>SAML</b>.</li>
                      <li><b>Client ID:</b> <code class="text-text-main font-mono">{{ samlForm.samlIssuer || 'urn:9router:sp' }}</code></li>
                      <li><b>Master SAML Processing URL:</b> <code class="text-text-main font-mono">{{ samlAcsUrl }}</code></li>
                      <li>Export SAML Descriptor XML or copy IDP Certificate PEM.</li>
                    </ol>
                  </div>
                </div>
              </div>
            </div>

            <div class="p-3 rounded-lg border border-dashed border-brand-500/40 bg-brand-500/5 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
              <div>
                <p class="font-medium text-sm text-text-main">1-Click IdP Metadata XML Import</p>
                <p class="text-xs text-text-muted">Auto-fill SSO URL, Issuer &amp; Cert from XML metadata</p>
              </div>
              <Button type="button" variant="outline" size="sm" icon="upload_file" @click="idpMetadataFileRef?.click()">Upload Metadata XML</Button>
              <input ref="idpMetadataFileRef" type="file" accept=".xml,application/xml,text/xml" class="hidden" @change="handleIdpMetadataUpload" />
            </div>

            <div class="grid grid-cols-1 gap-4">
              <div class="flex flex-col gap-2">
                <label class="font-medium text-sm sm:text-base">Single Sign-On Service URL (samlEntryPoint)</label>
                <Input :model-value="samlForm.samlEntryPoint" placeholder="https://idp.example.com/app/saml/sso/..." :disabled="loading || samlLoading" @input="updateSamlForm('samlEntryPoint', $event.target.value)" />
              </div>
              <div class="flex flex-col gap-2">
                <label class="font-medium text-sm sm:text-base">SP Entity ID / Audience (samlIssuer)</label>
                <Input :model-value="samlForm.samlIssuer" placeholder="urn:9router:sp" :disabled="loading || samlLoading" @input="updateSamlForm('samlIssuer', $event.target.value)" />
              </div>
              <div class="flex flex-col gap-2">
                <div class="flex items-center justify-between">
                  <label class="font-medium text-sm sm:text-base">IdP X.509 Certificate (samlCert)</label>
                  <Button type="button" variant="outline" size="sm" icon="file_upload" @click="certFileRef?.click()">Upload Certificate</Button>
                  <input ref="certFileRef" type="file" accept=".crt,.pem,.cer,text/plain" class="hidden" @change="handleCertFileUpload" />
                </div>
                <textarea
                  v-model="samlForm.samlCert"
                  rows="4"
                  placeholder="-----BEGIN CERTIFICATE-----&#10;MIIC...&#10;-----END CERTIFICATE-----"
                  class="w-full p-2.5 rounded-lg border border-border bg-bg text-xs font-mono text-text-main focus:outline-none focus:border-primary"
                  :disabled="loading || samlLoading"
                />
                <p class="text-xs text-text-muted">Paste raw Base64 certificate or PEM block.</p>
              </div>
              <div class="grid grid-cols-1 sm:grid-cols-3 gap-4">
                <div class="flex flex-col gap-2">
                  <label class="font-medium text-sm sm:text-base">Login Button Label</label>
                  <Input :model-value="samlForm.samlLoginLabel" placeholder="Sign in with SAML SSO" :disabled="loading || samlLoading" @input="updateSamlForm('samlLoginLabel', $event.target.value)" />
                </div>
                <div class="flex flex-col gap-2">
                  <label class="font-medium text-sm sm:text-base">Email Claim Attribute</label>
                  <Input :model-value="samlForm.samlAttributeEmail" placeholder="email" :disabled="loading || samlLoading" @input="updateSamlForm('samlAttributeEmail', $event.target.value)" />
                </div>
                <div class="flex flex-col gap-2">
                  <label class="font-medium text-sm sm:text-base">Display Name Claim</label>
                  <Input :model-value="samlForm.samlAttributeName" placeholder="name" :disabled="loading || samlLoading" @input="updateSamlForm('samlAttributeName', $event.target.value)" />
                </div>
              </div>
            </div>

            <div class="flex flex-col gap-2 p-3 rounded-lg border border-border bg-bg text-xs sm:text-sm text-text-muted">
              <div class="flex items-center justify-between gap-2">
                <div>
                  <p class="font-medium text-text-main">ACS Callback URL</p>
                  <code class="block break-all font-mono text-xs">{{ samlAcsUrl }}</code>
                </div>
                <Button type="button" variant="outline" size="sm" icon="content_copy" @click="copyText(samlAcsUrl, samlStatus, 'ACS URL copied to clipboard!')">Copy</Button>
              </div>
              <div class="flex items-center justify-between gap-2 pt-2 border-t border-border/50">
                <div>
                  <p class="font-medium text-text-main">SP XML Metadata</p>
                  <code class="block break-all font-mono text-xs">{{ samlMetadataUrl }}</code>
                </div>
                <a :href="samlMetadataUrl" target="_blank" rel="noopener noreferrer" download="9router-sp-metadata.xml" class="inline-flex items-center gap-1 text-xs font-medium text-primary hover:underline">
                  <span class="material-symbols-outlined text-[16px]">download</span>
                  Download XML
                </a>
              </div>
            </div>

            <div class="flex flex-col sm:flex-row gap-2 pt-2 border-t border-border/50">
              <Button type="button" variant="primary" :loading="samlLoading" class-name="w-full sm:w-auto" @click="saveSamlSettings(oidcForm.authMode)">Save SAML settings</Button>
              <Button type="button" variant="outline" :loading="samlTestLoading" class-name="w-full sm:w-auto" @click="testSamlConnection">Test SAML settings</Button>
            </div>
            <p v-if="samlTestStatus.message" :class="`text-xs sm:text-sm ${samlTestStatus.type === 'error' ? 'text-red-500' : 'text-green-500'}`">{{ samlTestStatus.message }}</p>
            <p v-if="samlStatus.message" :class="`text-xs sm:text-sm ${samlStatus.type === 'error' ? 'text-red-500' : 'text-green-500'}`">{{ samlStatus.message }}</p>
          </div>

          <!-- OIDC Panel -->
          <div v-else class="flex flex-col gap-4 pt-2 border-t border-border/50">
            <div class="grid grid-cols-1 gap-4">
              <div class="flex flex-col gap-2">
                <label class="font-medium text-sm sm:text-base">Issuer URL</label>
                <Input :model-value="oidcForm.oidcIssuerUrl" placeholder="https://auth.example.com/application/o/9router/" :disabled="loading || oidcLoading" @input="updateOidcForm('oidcIssuerUrl', $event.target.value)" />
              </div>
              <div class="flex flex-col gap-2">
                <label class="font-medium text-sm sm:text-base">Client ID</label>
                <Input :model-value="oidcForm.oidcClientId" placeholder="9router-dashboard" :disabled="loading || oidcLoading" @input="updateOidcForm('oidcClientId', $event.target.value)" />
              </div>
              <div class="flex flex-col gap-2">
                <label class="font-medium text-sm sm:text-base">Client Secret</label>
                <Input v-model="oidcClientSecret" type="password" placeholder="Leave blank to keep existing secret" :disabled="loading || oidcLoading" />
                <p class="text-xs sm:text-sm text-text-muted">This value is write-only after saving.</p>
              </div>
              <div class="flex flex-col gap-2">
                <label class="font-medium text-sm sm:text-base">Scopes</label>
                <Input :model-value="oidcForm.oidcScopes" placeholder="openid profile email" :disabled="loading || oidcLoading" @input="updateOidcForm('oidcScopes', $event.target.value)" />
              </div>
              <div class="flex flex-col gap-2">
                <label class="font-medium text-sm sm:text-base">Login Button Label</label>
                <Input :model-value="oidcForm.oidcLoginLabel" placeholder="Sign in with OIDC" :disabled="loading || oidcLoading" @input="updateOidcForm('oidcLoginLabel', $event.target.value)" />
              </div>
            </div>
            <div class="rounded-lg border border-border bg-bg p-3 text-xs sm:text-sm text-text-muted">
              <p class="font-medium text-text-main mb-1">Redirect URI</p>
              <code class="block break-all font-mono">{{ oidcRedirectUri }}</code>
            </div>
            <div class="flex flex-col sm:flex-row gap-2 pt-2 border-t border-border/50">
              <Button type="button" variant="primary" :loading="oidcLoading" class-name="w-full sm:w-auto" @click="saveOidcSettings()">Save OIDC settings</Button>
              <Button type="button" variant="outline" :loading="oidcTestLoading" class-name="w-full sm:w-auto" @click="testOidcConnection">Test connection</Button>
            </div>
            <p v-if="oidcTestStatus.message" :class="`text-xs sm:text-sm ${oidcTestStatus.type === 'error' ? 'text-red-500' : 'text-green-500'}`">{{ oidcTestStatus.message }}</p>
            <p v-if="oidcStatus.message" :class="`text-xs sm:text-sm ${oidcStatus.type === 'error' ? 'text-red-500' : 'text-green-500'}`">{{ oidcStatus.message }}</p>
          </div>

          <p v-if="settings.authMode === 'oidc' || settings.authMode === 'saml' || settings.authMode === 'sso'" class="text-xs sm:text-sm text-amber-600 dark:text-amber-400">
            SSO login ({{ settings.ssoType === 'saml' ? 'SAML 2.0' : 'OIDC' }}) is currently active. Password login is disabled until you switch back.
          </p>
          <p v-if="settings.authMode === 'both'" class="text-xs sm:text-sm text-amber-600 dark:text-amber-400">
            Password and SSO login ({{ settings.ssoType === 'saml' ? 'SAML 2.0' : 'OIDC' }}) are both active.
          </p>
        </div>
      </Card>

      <!-- Routing Preferences -->
      <Card>
        <div class="flex items-center gap-3 mb-4">
          <div class="p-2 rounded-lg bg-blue-500/10 text-blue-500 shrink-0">
            <span class="material-symbols-outlined text-[20px]">route</span>
          </div>
          <h3 class="text-base sm:text-lg font-semibold">Routing Strategy</h3>
        </div>
        <div class="flex flex-col gap-4">
          <div class="flex items-start sm:items-center justify-between gap-4">
            <div class="flex-1 min-w-0">
              <p class="font-medium text-sm sm:text-base">Round Robin</p>
              <p class="text-xs sm:text-sm text-text-muted">Cycle through accounts to distribute load</p>
            </div>
            <Toggle :checked="settings.fallbackStrategy === 'round-robin'" :disabled="loading" @change="onFallbackStrategyChange($event)" />
          </div>
          <div v-if="settings.fallbackStrategy === 'round-robin'" class="flex items-start sm:items-center justify-between gap-4 pt-2 border-t border-border/50">
            <div class="flex-1 min-w-0">
              <p class="font-medium text-sm sm:text-base">Sticky Limit</p>
              <p class="text-xs sm:text-sm text-text-muted">Calls per account before switching</p>
            </div>
            <Input v-model="settings.stickyRoundRobinLimit" type="number" min="1" max="10" :disabled="loading" class-name="w-16 sm:w-20 text-center shrink-0" />
          </div>
          <div class="flex items-start sm:items-center justify-between gap-4 pt-4 border-t border-border/50">
            <div class="flex-1 min-w-0">
              <p class="font-medium text-sm sm:text-base">Combo Round Robin</p>
              <p class="text-xs sm:text-sm text-text-muted">Cycle through providers in combos instead of always starting with first</p>
            </div>
            <Toggle :checked="settings.comboStrategy === 'round-robin'" :disabled="loading" @change="onComboStrategyChange($event)" />
          </div>
          <div v-if="settings.comboStrategy === 'round-robin'" class="flex items-center justify-between pt-2 border-t border-border/50">
            <div>
              <p class="font-medium">Combo Sticky Limit</p>
              <p class="text-sm text-text-muted">Calls per combo model before switching</p>
            </div>
            <Input v-model="settings.comboStickyRoundRobinLimit" type="number" min="1" max="100" :disabled="loading" class-name="w-20 text-center" />
          </div>
          <p class="text-xs text-text-muted italic pt-2 border-t border-border/50">
            {{ settings.fallbackStrategy === 'round-robin' ? `Currently distributing requests across all available accounts with ${settings.stickyRoundRobinLimit || 3} calls per account.` : 'Currently using accounts in priority order (Fill First).' }}{{ settings.comboStrategy === 'round-robin' ? ` Combos rotate after ${settings.comboStickyRoundRobinLimit || 1} call${(settings.comboStickyRoundRobinLimit || 1) === 1 ? '' : 's'} per model.` : ' Combos always start with their first model.' }}
          </p>
        </div>
      </Card>

      <!-- Network -->
      <Card>
        <div class="flex items-center gap-3 mb-4">
          <div class="p-2 rounded-lg bg-purple-500/10 text-purple-500 shrink-0">
            <span class="material-symbols-outlined text-[20px]">wifi</span>
          </div>
          <h3 class="text-base sm:text-lg font-semibold">Network</h3>
        </div>
        <div class="flex flex-col gap-4">
          <div class="flex items-start sm:items-center justify-between gap-4">
            <div class="flex-1 min-w-0">
              <p class="font-medium text-sm sm:text-base">Outbound Proxy</p>
              <p class="text-xs sm:text-sm text-text-muted">Enable proxy for OAuth + provider outbound requests.</p>
            </div>
            <Toggle :checked="settings.outboundProxyEnabled === true" :disabled="loading || proxyLoading" @change="onProxyEnabledChange($event)" />
          </div>
          <form v-if="settings.outboundProxyEnabled === true" class="flex flex-col gap-4 pt-2 border-t border-border/50" @submit="onProxySubmit">
            <div class="flex flex-col gap-2">
              <label class="font-medium text-sm sm:text-base">Proxy URL</label>
              <Input v-model="proxyForm.outboundProxyUrl" placeholder="http://127.0.0.1:7897" :disabled="loading || proxyLoading" />
              <p class="text-xs sm:text-sm text-text-muted">Leave empty to inherit existing env proxy (if any).</p>
            </div>
            <div class="flex flex-col gap-2 pt-2 border-t border-border/50">
              <label class="font-medium text-sm sm:text-base">No Proxy</label>
              <Input v-model="proxyForm.outboundNoProxy" placeholder="localhost,127.0.0.1" :disabled="loading || proxyLoading" />
              <p class="text-xs sm:text-sm text-text-muted">Comma-separated hostnames/domains to bypass the proxy.</p>
            </div>
            <div class="pt-2 border-t border-border/50 flex flex-col sm:flex-row items-stretch sm:items-center gap-2">
              <Button type="button" variant="secondary" :loading="proxyTestLoading" :disabled="loading || proxyLoading" class-name="w-full sm:w-auto" @click="onProxyTest">Test proxy URL</Button>
              <Button type="submit" variant="primary" :loading="proxyLoading" class-name="w-full sm:w-auto">Apply</Button>
            </div>
          </form>
          <p v-if="proxyStatus.message" :class="`text-xs sm:text-sm ${proxyStatus.type === 'error' ? 'text-red-500' : 'text-green-500'} pt-2 border-t border-border/50`">{{ proxyStatus.message }}</p>
        </div>
      </Card>

      <!-- Observability Settings -->
      <Card>
        <div class="flex items-center gap-3 mb-4">
          <div class="p-2 rounded-lg bg-orange-500/10 text-orange-500 shrink-0">
            <span class="material-symbols-outlined text-[20px]">monitoring</span>
          </div>
          <h3 class="text-base sm:text-lg font-semibold">Observability</h3>
        </div>
        <div class="flex items-start sm:items-center justify-between gap-4">
          <div class="flex-1 min-w-0">
            <p class="font-medium text-sm sm:text-base">Enable Observability</p>
            <p class="text-xs sm:text-sm text-text-muted">Record request details for inspection in the logs view</p>
          </div>
          <Toggle :checked="observabilityEnabled" :disabled="loading" @change="onObservabilityChange($event)" />
        </div>
      </Card>

      <div class="flex flex-col sm:flex-row gap-2">
        <Button variant="outline" full-width icon="power_settings_new" class-name="text-red-500 border-red-200 hover:bg-red-50 hover:border-red-300" @click="shutdownOpen = true">Shutdown</Button>
        <Button variant="outline" full-width icon="logout" @click="handleLogout">Logout</Button>
      </div>

      <div class="text-center text-xs sm:text-sm text-text-muted py-4">
        <p>{{ APP_NAME }} v{{ APP_VERSION }}</p>
        <p class="mt-1">{{ isRemoteHost ? 'Remote Mode' : 'Local Mode - All data stored on your machine' }}</p>
      </div>
    </div>

    <LanguageSwitcher hide-trigger :is-open="langOpen" @close="onLangClose" />

    <ConfirmModal
      :is-open="shutdownOpen"
      title="Close Proxy"
      message="Are you sure you want to close the proxy server?"
      confirm-text="Close"
      cancel-text="Cancel"
      variant="danger"
      :loading="isShuttingDown"
      @close="shutdownOpen = false"
      @confirm="handleShutdown"
    />

    <Modal :is-open="dbAuth.open" title="Confirm Password" size="sm" @close="dbAuth = { open: false, mode: '', password: '' }">
      <p class="text-text-muted mb-3 text-sm">Enter your current password to {{ dbAuth.mode === 'export' ? 'export' : 'import' }} the database.</p>
      <Input v-model="dbAuth.password" type="password" placeholder="Current password" autofocus @keydown.enter="dbAuth.password && handleDbAuthConfirm()" />
      <template #footer>
        <Button variant="ghost" :disabled="dbLoading" @click="dbAuth = { open: false, mode: '', password: '' }">Cancel</Button>
        <Button variant="primary" :loading="dbLoading" :disabled="!dbAuth.password" @click="handleDbAuthConfirm">Confirm</Button>
      </template>
    </Modal>
  </div>
</template>
