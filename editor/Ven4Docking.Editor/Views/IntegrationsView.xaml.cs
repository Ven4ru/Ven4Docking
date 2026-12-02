using System.Windows;
using System.Windows.Controls;
using Ven4Docking.Editor.ViewModels;

namespace Ven4Docking.Editor.Views;

public partial class IntegrationsView : UserControl
{
    public IntegrationsView() => InitializeComponent();

    /// <summary>The calendar link is encrypted as soon as the box is left and the box is emptied: it is not kept in the clear.</summary>
    private void CalendarUrl_LostFocus(object sender, RoutedEventArgs e)
    {
        if (sender is not PasswordBox { DataContext: CalendarSourceItem item } box || box.Password.Length == 0) return;
        if (item.SetUrl(box.Password)) box.Clear();
    }
}
