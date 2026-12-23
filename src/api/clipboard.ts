import { message } from "ant-design-vue";
export async function copyText(text: string) {
  try {
    await navigator.clipboard.writeText(text);
    message.success("已复制");
  } catch {
    message.error("剪贴板不可用");
  }
}
