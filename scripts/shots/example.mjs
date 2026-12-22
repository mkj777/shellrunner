export default function change(data) {
  data.state.accounts.push(data.account("school", "School"));
  data.state.usage.school = data.usage(91, 63);
  data.shots.limits = async (page) => {
    await page.getByText("Limits", { exact: true }).click();
    await page.getByText("School").waitFor();
  };
}
