import { createApp } from "vue";
import { createPinia } from "pinia";
import { VxeTable, VxeColumn } from "vxe-table";
import "vxe-pc-ui/lib/style.css";
import "vxe-table/lib/style.css";
import "ant-design-vue/dist/reset.css";
import "./styles/theme.css";
import App from "./App.vue";
createApp(App).use(createPinia()).use(VxeTable).use(VxeColumn).mount("#app");
