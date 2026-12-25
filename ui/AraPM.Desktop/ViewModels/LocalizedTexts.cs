using AraPM.Desktop.Core;

namespace AraPM.Desktop.ViewModels;

/// Локализуемые заголовки колонок таблицы записей. Меню и кнопки больше
/// здесь не живут: их строит UiBuilder по [UiButton]-атрибутам и пересобирает
/// при смене языка. Геттеры читают Localizer «вживую»; при смене языка
/// MainViewModel вызывает Refresh(), и все привязки перерисовываются.
public sealed class LocalizedTexts : ViewModelBase
{
    public string AppTitle => Localizer.T("app.title");

    public string ColTitle => Localizer.T("col.title");
    public string ColLogin => Localizer.T("col.login");
    public string ColPassword => Localizer.T("col.password");
    public string ColUrl => Localizer.T("col.url");

    public void Refresh()
    {
        Raise(nameof(AppTitle));
        Raise(nameof(ColTitle));
        Raise(nameof(ColLogin));
        Raise(nameof(ColPassword));
        Raise(nameof(ColUrl));
    }
}