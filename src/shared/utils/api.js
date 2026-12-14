// ponytail: static preview; asal melakukan request HTTP untuk get/post/put/del — semua menjadi no-op yang mengembalikan objek kosong di mode statis, ganti dengan respons API asal saat endpoint terport.

export async function get(url, options = {}) {
  return {};
}

export async function post(url, data, options = {}) {
  return {};
}

export async function put(url, data, options = {}) {
  return {};
}

export async function del(url, options = {}) {
  return {};
}

const api = { get, post, put, del };
export default api;
