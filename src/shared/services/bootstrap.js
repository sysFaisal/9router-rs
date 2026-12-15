// ponytail: no-op aman di runtime client; asal menjalankan initializeApp (tunnel/MITM/DNS/polling) sebagai side-effect saat modul dimuat — dilewati seluruhnya di runtime client.

export default function bootstrap() {
  return undefined;
}
