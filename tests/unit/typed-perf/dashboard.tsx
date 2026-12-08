// Type-performance fixture (ADR 0009): a dashboard with deep data and every typed rule in
// use, registered with two more kits (a 3-kit union). typed.test.tsx type-checks it with
// `tsc --extendedDiagnostics` under a fixed instantiation budget. Written out (no loops) so
// every element is checked on its own.
import {
  Button, Chart, Gauge, HStack, Label, Progress, Repeat, Text, Toggle, Use, VStack,
  defineActivity, defineWidget, ref, t, type PathHandle, type WidgetElement,
} from "tauri-plugin-widgets-api/jsx";

type Point = { label: string; value: number };
type Row = { id: string; title: string; ok: boolean; value: number; trend: Point[]; owner: { name: string; team: { name: string; lead: { name: string; online: boolean } } } };
type Group = {
  total: number; delta: number; label: string; status: "up" | "down" | "flat"; updated: string;
  rows: Row[]; points: Point[];
  meta: { source: string; region: { code: string; zone: { name: string; dc: { id: string; load: number } } } };
};

const dash = defineWidget({
  data: {
    sales: {} as Group,
    traffic: {} as Group,
    servers: {} as Group,
    orders: {} as Group,
    users: {} as Group,
    billing: {} as Group,
    alerts: {} as Group,
    deploys: {} as Group,
  },
  state: { tab: "sales", expanded: false, page: 0, filter: "" },
  strings: { en: { sales: "Sales", traffic: "Traffic", servers: "Servers", orders: "Orders", users: "Users", billing: "Billing", alerts: "Alerts", deploys: "Deploys" }, de: { sales: "Sales", traffic: "Traffic", servers: "Servers", orders: "Orders", users: "Users", billing: "Billing", alerts: "Alerts", deploys: "Deploys" } },
  templates: {
    kpi: (arg: PathHandle<{ label: string; value: number; ok: boolean }>): WidgetElement => (
      <VStack when={{ path: arg.ok, eq: true }}>
        <Text>{arg.label}</Text>
        <Progress value={0} bind={{ value: arg.value }} />
      </VStack>
    ),
  },
});
const weather = defineWidget({ data: { temp: 0, city: "", hourly: [] as Point[] }, state: { unit: "c" }, strings: { en: { feels: "Feels" } } });
const ride = defineActivity({ name: "ride", data: { driver: "", eta: 0, progress: 0 } });

declare module "tauri-plugin-widgets-api/jsx" {
  interface Register {
    widget: typeof dash | typeof weather | typeof ride;
  }
}

export const large = dash.config({
  large: (
    <VStack spacing={4}>
      <HStack when={{ all: [{ path: "state.tab", eq: "sales" }, { not: { path: "data.sales.status", eq: "flat" } }] }}>
        <Label systemName="chart.bar" bind={{ text: "t.sales" }}>sales</Label>
        <Text bind={{ content: "data.sales.label" }} when={{ path: "data.sales.delta", gt: 0 }}>{ref("data.sales.updated")}</Text>
        <Gauge value={0} bind={{ value: "data.sales.total", label: "data.sales.meta.region.code" }} />
        <Progress value={0} bind={{ value: "data.sales.meta.region.zone.dc.load", total: "data.sales.delta" }} />
        <Chart chartType="line" bind={{ chartData: "data.sales.points" }} />
        <Toggle isOn={false} bind={{ isOn: "state.expanded" }} set={{ expanded: "$toggle" }} />
        <Button set={{ page: "$inc", tab: "sales" }}>{t("sales")}</Button>
      </HStack>
      <Repeat each="data.sales.rows" limit={5}>
        {(row, i) => (
          <HStack when={{ any: [{ path: row.ok, eq: true }, { path: row.value, gte: 10 }] }}>
            <Text>{`${i}. ${row.title} – ${row.owner.team.lead.name}`}</Text>
            <Toggle isOn={false} bind={{ isOn: row.owner.team.lead.online }} />
            <Chart chartType="bar" bind={{ chartData: row.trend }} />
            <Use template="kpi" args={{ label: row.title, value: row.value, ok: row.ok }} />
          </HStack>
        )}
      </Repeat>
      <HStack when={{ all: [{ path: "state.tab", eq: "traffic" }, { not: { path: "data.traffic.status", eq: "flat" } }] }}>
        <Label systemName="chart.bar" bind={{ text: "t.traffic" }}>traffic</Label>
        <Text bind={{ content: "data.traffic.label" }} when={{ path: "data.traffic.delta", gt: 0 }}>{ref("data.traffic.updated")}</Text>
        <Gauge value={0} bind={{ value: "data.traffic.total", label: "data.traffic.meta.region.code" }} />
        <Progress value={0} bind={{ value: "data.traffic.meta.region.zone.dc.load", total: "data.traffic.delta" }} />
        <Chart chartType="line" bind={{ chartData: "data.traffic.points" }} />
        <Toggle isOn={false} bind={{ isOn: "state.expanded" }} set={{ expanded: "$toggle" }} />
        <Button set={{ page: "$inc", tab: "traffic" }}>{t("traffic")}</Button>
      </HStack>
      <Repeat each="data.traffic.rows" limit={5}>
        {(row, i) => (
          <HStack when={{ any: [{ path: row.ok, eq: true }, { path: row.value, gte: 10 }] }}>
            <Text>{`${i}. ${row.title} – ${row.owner.team.lead.name}`}</Text>
            <Toggle isOn={false} bind={{ isOn: row.owner.team.lead.online }} />
            <Chart chartType="bar" bind={{ chartData: row.trend }} />
            <Use template="kpi" args={{ label: row.title, value: row.value, ok: row.ok }} />
          </HStack>
        )}
      </Repeat>
      <HStack when={{ all: [{ path: "state.tab", eq: "servers" }, { not: { path: "data.servers.status", eq: "flat" } }] }}>
        <Label systemName="chart.bar" bind={{ text: "t.servers" }}>servers</Label>
        <Text bind={{ content: "data.servers.label" }} when={{ path: "data.servers.delta", gt: 0 }}>{ref("data.servers.updated")}</Text>
        <Gauge value={0} bind={{ value: "data.servers.total", label: "data.servers.meta.region.code" }} />
        <Progress value={0} bind={{ value: "data.servers.meta.region.zone.dc.load", total: "data.servers.delta" }} />
        <Chart chartType="line" bind={{ chartData: "data.servers.points" }} />
        <Toggle isOn={false} bind={{ isOn: "state.expanded" }} set={{ expanded: "$toggle" }} />
        <Button set={{ page: "$inc", tab: "servers" }}>{t("servers")}</Button>
      </HStack>
      <Repeat each="data.servers.rows" limit={5}>
        {(row, i) => (
          <HStack when={{ any: [{ path: row.ok, eq: true }, { path: row.value, gte: 10 }] }}>
            <Text>{`${i}. ${row.title} – ${row.owner.team.lead.name}`}</Text>
            <Toggle isOn={false} bind={{ isOn: row.owner.team.lead.online }} />
            <Chart chartType="bar" bind={{ chartData: row.trend }} />
            <Use template="kpi" args={{ label: row.title, value: row.value, ok: row.ok }} />
          </HStack>
        )}
      </Repeat>
      <HStack when={{ all: [{ path: "state.tab", eq: "orders" }, { not: { path: "data.orders.status", eq: "flat" } }] }}>
        <Label systemName="chart.bar" bind={{ text: "t.orders" }}>orders</Label>
        <Text bind={{ content: "data.orders.label" }} when={{ path: "data.orders.delta", gt: 0 }}>{ref("data.orders.updated")}</Text>
        <Gauge value={0} bind={{ value: "data.orders.total", label: "data.orders.meta.region.code" }} />
        <Progress value={0} bind={{ value: "data.orders.meta.region.zone.dc.load", total: "data.orders.delta" }} />
        <Chart chartType="line" bind={{ chartData: "data.orders.points" }} />
        <Toggle isOn={false} bind={{ isOn: "state.expanded" }} set={{ expanded: "$toggle" }} />
        <Button set={{ page: "$inc", tab: "orders" }}>{t("orders")}</Button>
      </HStack>
      <Repeat each="data.orders.rows" limit={5}>
        {(row, i) => (
          <HStack when={{ any: [{ path: row.ok, eq: true }, { path: row.value, gte: 10 }] }}>
            <Text>{`${i}. ${row.title} – ${row.owner.team.lead.name}`}</Text>
            <Toggle isOn={false} bind={{ isOn: row.owner.team.lead.online }} />
            <Chart chartType="bar" bind={{ chartData: row.trend }} />
            <Use template="kpi" args={{ label: row.title, value: row.value, ok: row.ok }} />
          </HStack>
        )}
      </Repeat>
      <HStack when={{ all: [{ path: "state.tab", eq: "users" }, { not: { path: "data.users.status", eq: "flat" } }] }}>
        <Label systemName="chart.bar" bind={{ text: "t.users" }}>users</Label>
        <Text bind={{ content: "data.users.label" }} when={{ path: "data.users.delta", gt: 0 }}>{ref("data.users.updated")}</Text>
        <Gauge value={0} bind={{ value: "data.users.total", label: "data.users.meta.region.code" }} />
        <Progress value={0} bind={{ value: "data.users.meta.region.zone.dc.load", total: "data.users.delta" }} />
        <Chart chartType="line" bind={{ chartData: "data.users.points" }} />
        <Toggle isOn={false} bind={{ isOn: "state.expanded" }} set={{ expanded: "$toggle" }} />
        <Button set={{ page: "$inc", tab: "users" }}>{t("users")}</Button>
      </HStack>
      <Repeat each="data.users.rows" limit={5}>
        {(row, i) => (
          <HStack when={{ any: [{ path: row.ok, eq: true }, { path: row.value, gte: 10 }] }}>
            <Text>{`${i}. ${row.title} – ${row.owner.team.lead.name}`}</Text>
            <Toggle isOn={false} bind={{ isOn: row.owner.team.lead.online }} />
            <Chart chartType="bar" bind={{ chartData: row.trend }} />
            <Use template="kpi" args={{ label: row.title, value: row.value, ok: row.ok }} />
          </HStack>
        )}
      </Repeat>
      <HStack when={{ all: [{ path: "state.tab", eq: "billing" }, { not: { path: "data.billing.status", eq: "flat" } }] }}>
        <Label systemName="chart.bar" bind={{ text: "t.billing" }}>billing</Label>
        <Text bind={{ content: "data.billing.label" }} when={{ path: "data.billing.delta", gt: 0 }}>{ref("data.billing.updated")}</Text>
        <Gauge value={0} bind={{ value: "data.billing.total", label: "data.billing.meta.region.code" }} />
        <Progress value={0} bind={{ value: "data.billing.meta.region.zone.dc.load", total: "data.billing.delta" }} />
        <Chart chartType="line" bind={{ chartData: "data.billing.points" }} />
        <Toggle isOn={false} bind={{ isOn: "state.expanded" }} set={{ expanded: "$toggle" }} />
        <Button set={{ page: "$inc", tab: "billing" }}>{t("billing")}</Button>
      </HStack>
      <Repeat each="data.billing.rows" limit={5}>
        {(row, i) => (
          <HStack when={{ any: [{ path: row.ok, eq: true }, { path: row.value, gte: 10 }] }}>
            <Text>{`${i}. ${row.title} – ${row.owner.team.lead.name}`}</Text>
            <Toggle isOn={false} bind={{ isOn: row.owner.team.lead.online }} />
            <Chart chartType="bar" bind={{ chartData: row.trend }} />
            <Use template="kpi" args={{ label: row.title, value: row.value, ok: row.ok }} />
          </HStack>
        )}
      </Repeat>
      <HStack when={{ all: [{ path: "state.tab", eq: "alerts" }, { not: { path: "data.alerts.status", eq: "flat" } }] }}>
        <Label systemName="chart.bar" bind={{ text: "t.alerts" }}>alerts</Label>
        <Text bind={{ content: "data.alerts.label" }} when={{ path: "data.alerts.delta", gt: 0 }}>{ref("data.alerts.updated")}</Text>
        <Gauge value={0} bind={{ value: "data.alerts.total", label: "data.alerts.meta.region.code" }} />
        <Progress value={0} bind={{ value: "data.alerts.meta.region.zone.dc.load", total: "data.alerts.delta" }} />
        <Chart chartType="line" bind={{ chartData: "data.alerts.points" }} />
        <Toggle isOn={false} bind={{ isOn: "state.expanded" }} set={{ expanded: "$toggle" }} />
        <Button set={{ page: "$inc", tab: "alerts" }}>{t("alerts")}</Button>
      </HStack>
      <Repeat each="data.alerts.rows" limit={5}>
        {(row, i) => (
          <HStack when={{ any: [{ path: row.ok, eq: true }, { path: row.value, gte: 10 }] }}>
            <Text>{`${i}. ${row.title} – ${row.owner.team.lead.name}`}</Text>
            <Toggle isOn={false} bind={{ isOn: row.owner.team.lead.online }} />
            <Chart chartType="bar" bind={{ chartData: row.trend }} />
            <Use template="kpi" args={{ label: row.title, value: row.value, ok: row.ok }} />
          </HStack>
        )}
      </Repeat>
      <HStack when={{ all: [{ path: "state.tab", eq: "deploys" }, { not: { path: "data.deploys.status", eq: "flat" } }] }}>
        <Label systemName="chart.bar" bind={{ text: "t.deploys" }}>deploys</Label>
        <Text bind={{ content: "data.deploys.label" }} when={{ path: "data.deploys.delta", gt: 0 }}>{ref("data.deploys.updated")}</Text>
        <Gauge value={0} bind={{ value: "data.deploys.total", label: "data.deploys.meta.region.code" }} />
        <Progress value={0} bind={{ value: "data.deploys.meta.region.zone.dc.load", total: "data.deploys.delta" }} />
        <Chart chartType="line" bind={{ chartData: "data.deploys.points" }} />
        <Toggle isOn={false} bind={{ isOn: "state.expanded" }} set={{ expanded: "$toggle" }} />
        <Button set={{ page: "$inc", tab: "deploys" }}>{t("deploys")}</Button>
      </HStack>
      <Repeat each="data.deploys.rows" limit={5}>
        {(row, i) => (
          <HStack when={{ any: [{ path: row.ok, eq: true }, { path: row.value, gte: 10 }] }}>
            <Text>{`${i}. ${row.title} – ${row.owner.team.lead.name}`}</Text>
            <Toggle isOn={false} bind={{ isOn: row.owner.team.lead.online }} />
            <Chart chartType="bar" bind={{ chartData: row.trend }} />
            <Use template="kpi" args={{ label: row.title, value: row.value, ok: row.ok }} />
          </HStack>
        )}
      </Repeat>
    </VStack>
  ),
});
