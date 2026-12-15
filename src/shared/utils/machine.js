import { getConsistentMachineId } from "./machineId.js";

// Get machine ID using node-machine-id with salt
// ponytail: machineId server tidak dibaca di client; stub kosong (lihat machineId.js).
export async function getMachineId() {
  return await getConsistentMachineId();
}
