<script setup lang="ts">
import { computed, nextTick, shallowRef, useId, useTemplateRef } from "vue";
import { useI18n } from "vue-i18n";
import type { Server, ServerState } from "../api";
import {
  addGroup,
  arrange,
  isSamePlace,
  moveGroup,
  moveServer,
  removeGroup,
  renameGroup,
  stepOfGroup,
  stepOfServer,
  toggleGroup,
  type Place,
  type ServerGroup,
} from "../panelOrder";
import { changeOrder, savedOrder } from "../savedOrder";
import { partOf, usePanelDrag } from "../usePanelDrag";
import { warningsOf } from "../warnings";
import AppDialog from "./AppDialog.vue";
import DraggedRow from "./DraggedRow.vue";
import GroupNameDialog from "./GroupNameDialog.vue";
import PanelGroupHead from "./PanelGroupHead.vue";
import PanelServer from "./PanelServer.vue";

/** The servers, in the groups and the order of the user, who can change both here. */
const { servers, states, failures, selected } = defineProps<{
  servers: readonly Server[];
  states: ReadonlyMap<string, ServerState>;
  /** Why the last action of each server failed. */
  failures: ReadonlyMap<string, unknown>;
  selected: Server | undefined;
  isCollapsed: boolean;
}>();
const emit = defineEmits<{ select: [server: Server] }>();
const { t } = useI18n();
const id = useId();

const arranged = computed(() => arrange(savedOrder.value, servers));
/** The servers without a group are one more, and always the last one. */
const sections = computed<{ group: ServerGroup | null; servers: readonly Server[] }[]>(() => [
  ...arranged.value.groups.map((group) => ({ group, servers: group.servers })),
  { group: null, servers: arranged.value.loose },
]);

const warnings = computed(
  () =>
    new Map(
      servers.map(({ path }) => [
        path,
        warningsOf(states.get(path), failures.has(path))
          .map((text) => t(text))
          .join(". "),
      ]),
    ),
);
const warningOf = ({ path }: Server) => warnings.value.get(path) ?? "";
/** A closed group must not hide that something went wrong. */
const warningOfGroup = ({ servers }: ServerGroup) =>
  servers
    .filter(warningOf)
    .map((server) => `${server.name}: ${warningOf(server)}`)
    .join(". ");

const area = useTemplateRef("area");
const { dragged, pointer, grab, taker, line } = usePanelDrag({
  area,
  arranged,
  moveServer: (server, to) => void place(server, to),
  moveGroup: (group, before) => void placeGroup(group, before),
});
const isInTheAir = (item: Server | ServerGroup) =>
  dragged.value?.kind === "server"
    ? "path" in item && dragged.value.server.path === item.path
    : "id" in item && dragged.value?.group.id === item.id;
const hasLooseTitle = computed(
  () =>
    arranged.value.groups.length > 0 &&
    (arranged.value.loose.length > 0 || dragged.value?.kind === "server"),
);

const announcement = shallowRef("");
function announce(name: string, index: number, total: number, group: string | null) {
  const place = { name, position: index + 1, total };
  announcement.value =
    group === null ? t("groups.placed", place) : t("groups.placedIn", { ...place, group });
}

/** Shows what has moved. Its row is a new one if its group changes, and the focus is lost. */
function follow(row: Element | null | undefined) {
  row?.scrollIntoView({ block: "nearest" });
  if (document.activeElement !== document.body) return;
  row?.querySelector("button")?.focus({ preventScroll: true });
}

async function place({ name, path }: Server, to: Place) {
  if (isSamePlace(arranged.value, path, to)) return;
  changeOrder(moveServer(savedOrder.value, servers, path, to));
  await nextTick();
  const { groups } = arranged.value;
  const placeIn = (list: readonly Server[]) => list.findIndex((server) => server.path === path);
  const section = sections.value.find((item) => placeIn(item.servers) >= 0);
  if (!section) return;
  const none = groups.length ? t("groups.none") : null;
  announce(name, placeIn(section.servers), section.servers.length, section.group?.name ?? none);
  const part = partOf(area.value, section.group?.id ?? null);
  // A closed group shows only its name
  follow(part?.querySelector(`[data-path="${CSS.escape(path)}"]`) ?? part);
}

async function placeGroup(group: number, before: number | null) {
  const next = moveGroup(savedOrder.value, group, before);
  changeOrder(next);
  await nextTick();
  const index = next.groups.findIndex((item) => item.id === group);
  if (index < 0) return;
  announce(next.groups[index].name, index, next.groups.length, null);
  follow(partOf(area.value, group)?.firstElementChild);
}

function step(server: Server, by: 1 | -1) {
  const to = stepOfServer(arranged.value, server.path, by);
  if (to) void place(server, to);
}

function stepGroup(group: number, by: 1 | -1) {
  const before = stepOfGroup(arranged.value.groups, group, by);
  if (before !== undefined) void placeGroup(group, before);
}

type Question =
  /** This server goes to the new group. */
  { kind: "new"; server: Server | null } | { kind: "rename" | "remove"; group: ServerGroup };
const question = shallowRef<Question | null>(null);

async function create(name: string, server: Server | null) {
  const next = addGroup(savedOrder.value, name);
  const group = next.groups[next.groups.length - 1].id;
  changeOrder(next);
  if (server) return place(server, { group, before: null });
  await nextTick();
  partOf(area.value, group)?.scrollIntoView({ block: "nearest" });
}

async function remove(group: number) {
  question.value = null;
  changeOrder(removeGroup(savedOrder.value, servers, group));
  await nextTick();
  follow(area.value);
}

/** A group that looks empty can have the servers of another folder. */
function askToRemove(group: ServerGroup) {
  const saved = savedOrder.value.groups.find(({ id }) => id === group.id);
  if (saved?.servers.length) question.value = { kind: "remove", group };
  else void remove(group.id);
}
</script>

<template>
  <div class="flex min-h-8 items-center gap-2" :class="{ 'sr-only': isCollapsed }">
    <h1 :id="`${id}-title`" class="min-w-0 flex-1 truncate pl-3 text-sm font-medium text-muted">
      {{ t("servers") }}
    </h1>
    <!-- With its text, because a plus sign alone looks like a new server -->
    <button
      v-if="servers.length && !isCollapsed"
      type="button"
      class="flex h-8 shrink-0 items-center gap-1.5 rounded-lg px-2 text-sm text-muted transition-colors hover:bg-raised hover:text-text"
      @click="question = { kind: 'new', server: null }"
    >
      <svg
        viewBox="0 0 16 16"
        class="size-4"
        fill="none"
        stroke="currentColor"
        stroke-width="1.500"
        stroke-linecap="round"
        stroke-linejoin="round"
        aria-hidden="true"
      >
        <path
          d="M14.250 7V6A1.250 1.250 0 0 0 13 4.750H8L6.500 2.750H3A1.250 1.250 0 0 0 1.750 4v8A1.250 1.250 0 0 0 3 13.250h5.250"
        />
        <path d="M12.500 9.500v5M10 12h5" />
      </svg>
      {{ t("groups.new") }}
    </button>
  </div>
  <nav
    ref="area"
    class="min-h-0 flex-1 space-y-1 overflow-y-auto select-none"
    :aria-labelledby="`${id}-title`"
  >
    <template v-if="servers.length">
      <section
        v-for="{ group, servers: inside } in sections"
        :key="group?.id ?? 'none'"
        :data-group="group?.id ?? 'none'"
        class="space-y-1 rounded-lg -outline-offset-2"
        :class="{
          'outline-2 outline-brand': taker !== undefined && taker === (group?.id ?? null),
          'outline-2 outline-control outline-dashed *:opacity-0': group && isInTheAir(group),
          'border-t border-line pt-1': !group && isCollapsed && hasLooseTitle,
        }"
      >
        <PanelGroupHead
          v-if="group"
          :group="group"
          :is-collapsed="isCollapsed"
          :has-running="
            group.isClosed && inside.some(({ path }) => states.get(path)?.state === 'running')
          "
          :warning="group.isClosed ? warningOfGroup(group) : ''"
          :has-selected="group.isClosed && inside.some((server) => server === selected)"
          @toggle="changeOrder(toggleGroup(savedOrder, group.id))"
          @grab="(event) => grab(event, { kind: 'group', group })"
          @step="(by) => stepGroup(group.id, by)"
          @rename="question = { kind: 'rename', group }"
          @remove="askToRemove(group)"
        />
        <h2
          v-else-if="hasLooseTitle"
          class="pt-2 pr-3 pb-1 pl-5.5 text-sm font-semibold text-muted"
          :class="{ 'sr-only': isCollapsed }"
        >
          {{ t("groups.none") }}
        </h2>
        <ul v-if="inside.length && !group?.isClosed" class="space-y-1">
          <PanelServer
            v-for="server in inside"
            :key="server.path"
            :server="server"
            :status="states.get(server.path)"
            :warning="warningOf(server)"
            :is-selected="server === selected"
            :is-collapsed="isCollapsed"
            :is-dragged="isInTheAir(server)"
            :groups="arranged.groups"
            :group="group?.id ?? null"
            @select="emit('select', server)"
            @grab="(event) => grab(event, { kind: 'server', server })"
            @step="(by) => step(server, by)"
            @move-to="(to) => place(server, { group: to, before: null })"
            @new-group="question = { kind: 'new', server }"
          />
        </ul>
        <p
          v-else-if="group && !group.isClosed && !isCollapsed"
          class="pr-3 pb-2 pl-5.5 text-sm text-muted"
        >
          {{ t("groups.empty") }}
        </p>
      </section>
    </template>
  </nav>
  <p role="status" class="sr-only">{{ announcement }}</p>

  <DraggedRow
    v-if="dragged"
    :item="dragged"
    :status="dragged.kind === 'server' ? states.get(dragged.server.path) : undefined"
    :pointer="pointer"
    :width="area?.clientWidth ?? 0"
    :is-collapsed="isCollapsed"
  />
  <div
    v-if="line"
    class="pointer-events-none fixed z-50 rounded-full bg-brand"
    :style="line"
    aria-hidden="true"
  />

  <GroupNameDialog
    v-if="question?.kind === 'new'"
    :title="t('groups.new')"
    :action="t('groups.create')"
    @save="(name) => question?.kind === 'new' && create(name, question.server)"
    @close="question = null"
  />
  <GroupNameDialog
    v-else-if="question?.kind === 'rename'"
    :title="t('groups.rename')"
    :action="t('groups.save')"
    :name="question.group.name"
    @save="
      (name) =>
        question?.kind === 'rename' &&
        changeOrder(renameGroup(savedOrder, question.group.id, name))
    "
    @close="question = null"
  />
  <AppDialog
    v-else-if="question?.kind === 'remove'"
    :title="t('groups.removeTitle', { name: question.group.name })"
    @close="question = null"
  >
    <p>{{ t("groups.removeText") }}</p>
    <template #actions>
      <button type="button" class="btn" autofocus @click="question = null">
        {{ t("cancel") }}
      </button>
      <button
        type="button"
        class="btn btn-brand"
        @click="question?.kind === 'remove' && remove(question.group.id)"
      >
        {{ t("groups.remove") }}
      </button>
    </template>
  </AppDialog>
</template>
