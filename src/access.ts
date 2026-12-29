/** What every screen receives from the application frame. */
import type { MyPermissions } from "./operations/api";
import type { Route } from "./navigation";

export type Access = { me: MyPermissions; can: (code: string) => boolean; canEverywhere: (code: string) => boolean };
export type ScreenProps = { access: Access; notify: (text: string) => void; go: (route: Route) => void };

export function accessOf(me: MyPermissions): Access {
  return { me, can: (code) => me.any.includes(code), canEverywhere: (code) => me.businessWide.includes(code) };
}
