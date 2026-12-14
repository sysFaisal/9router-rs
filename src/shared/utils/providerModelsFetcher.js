// ponytail: static preview; asal mengambil model saran lewat backend (cache 10 menit) — di mode statis selalu mengembalikan array kosong, ganti dengan respons API asal saat endpoint terport.

export async function fetchSuggestedModels(fetcher) {
  return [];
}
