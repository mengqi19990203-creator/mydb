<script setup lang="ts">
import { computed } from "vue";
import type { Driver } from "../lib/types";
import antdbIcon from "../assets/drivers/antdb.png";
import gaussdbIcon from "../assets/drivers/gaussdb.png";
import gbaseIcon from "../assets/drivers/gbase.png";
import goldendbIcon from "../assets/drivers/goldendb.png";
import greatsqlIcon from "../assets/drivers/greatsql.png";
import highgoIcon from "../assets/drivers/highgo.png";
import ivorysqlIcon from "../assets/drivers/ivorysql.png";
import kingbaseIcon from "../assets/drivers/kingbase.png";
import mariadbIcon from "../assets/drivers/mariadb.svg";
import mogdbIcon from "../assets/drivers/mogdb.png";
import mongodbIcon from "../assets/drivers/mongodb.svg";
import mysqlIcon from "../assets/drivers/mysql.svg";
import oceanbaseIcon from "../assets/drivers/oceanbase.svg";
import opengaussIcon from "../assets/drivers/opengauss.png";
import panweidbIcon from "../assets/drivers/panweidb.png";
import polardbIcon from "../assets/drivers/polardb.png";
import polardbxIcon from "../assets/drivers/polardbx.png";
import postgresIcon from "../assets/drivers/postgresql.svg";
import redisIcon from "../assets/drivers/redis.svg";
import sqliteIcon from "../assets/drivers/sqlite.svg";
import tdsqlIcon from "../assets/drivers/tdsql.png";
import tidbIcon from "../assets/drivers/tidb.svg";
import vastbaseIcon from "../assets/drivers/vastbase.png";

const props = defineProps<{
  driver: Driver;
  flavor?: string;
  size?: number;
}>();

const ICONS: Record<Driver, string> = {
  mongodb: mongodbIcon,
  mysql: mysqlIcon,
  postgres: postgresIcon,
  redis: redisIcon,
  sqlite: sqliteIcon,
};

// Vendors with a dedicated brand icon; every other flavor falls back to the
// protocol driver's icon.
const FLAVOR_ICONS: Record<string, string> = {
  antdb: antdbIcon,
  gaussdb: gaussdbIcon,
  gbase8c: gbaseIcon,
  goldendb: goldendbIcon,
  greatsql: greatsqlIcon,
  highgo: highgoIcon,
  ivorysql: ivorysqlIcon,
  kingbase: kingbaseIcon,
  mariadb: mariadbIcon,
  mogdb: mogdbIcon,
  oceanbase: oceanbaseIcon,
  opengauss: opengaussIcon,
  panweidb: panweidbIcon,
  polardb_mysql: polardbIcon,
  polardb_pg: polardbIcon,
  polardbx: polardbxIcon,
  tdsql: tdsqlIcon,
  tidb: tidbIcon,
  vastbase: vastbaseIcon,
};

const icon = computed(
  () => FLAVOR_ICONS[props.flavor ?? ""] ?? ICONS[props.driver],
);
</script>

<template>
  <img
    class="driver-icon"
    :src="icon"
    :data-flavor="flavor || undefined"
    :width="size ?? 18"
    :height="size ?? 18"
    alt=""
    aria-hidden="true"
    draggable="false"
  />
</template>
