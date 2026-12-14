import { getConsistentMachineId } from "./machineId.js";

// Get machine ID using node-machine-id with salt
// ponytail: static preview; machineId server diganti stub kosong (lihat machineId.js).
export async function getMachineId() {
  return await getConsistentMachineId();
}
